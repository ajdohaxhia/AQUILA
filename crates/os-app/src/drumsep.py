# Copyright (C) 2024 Roman Solovyev (ZFTurbo)
# SPDX-License-Identifier: MIT
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

# MDX23C TFC-TDF v3 inference adapted for the aufr33/jarredou DrumSep checkpoint.
# https://github.com/ZFTurbo/Music-Source-Separation-Training/blob/main/models/mdx23c_tfc_tdf_v3.py
# The license below covers code only. Model weights are a separate optional download.
# MIT License
#
# Copyright (c) 2024 Roman Solovyev (ZFTurbo)
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in all
# copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

from contextlib import ExitStack

import soundfile as sf
import torch
from torch import nn
from torch.nn import functional as F
from demucs.audio import convert_audio

# Checkpoint output order differs from the Playlist order.
STEMS = ("kick", "snare", "toms", "hihat", "ride", "crash")
WEIGHTS = "aufr33-jarredou_DrumSep_model_mdx23c_ep_141_sdr_10.8059.ckpt"
RATE = 44100
CHUNK = 512 * 255


def activated(channels, op):
    return nn.Sequential(nn.InstanceNorm2d(channels, affine=True), nn.GELU(), op)


class TfcTdf(nn.Module):
    def __init__(self, inputs, channels, bins):
        super().__init__()
        self.blocks = nn.ModuleList()
        for _ in range(2):
            block = nn.Module()
            block.tfc1 = activated(inputs, nn.Conv2d(inputs, channels, 3, padding=1, bias=False))
            block.tdf = nn.Sequential(
                *activated(channels, nn.Linear(bins, bins // 4, bias=False)),
                *activated(channels, nn.Linear(bins // 4, bins, bias=False)),
            )
            block.tfc2 = activated(channels, nn.Conv2d(channels, channels, 3, padding=1, bias=False))
            block.shortcut = nn.Conv2d(inputs, channels, 1, bias=False)
            self.blocks.append(block)
            inputs = channels

    def forward(self, x):
        for block in self.blocks:
            residual = block.shortcut(x)
            x = block.tfc1(x)
            x = block.tfc2(x + block.tdf(x)) + residual
        return x


class DrumSep(nn.Module):
    def __init__(self):
        super().__init__()
        self.first_conv = nn.Conv2d(16, 128, 1, bias=False)
        self.encoder_blocks = nn.ModuleList()
        self.decoder_blocks = nn.ModuleList()
        for level in range(5):
            c, bins = 128 * (level + 1), 256 >> level
            encoder, decoder = nn.Module(), nn.Module()
            encoder.tfc_tdf = TfcTdf(c, c, bins)
            encoder.downscale = nn.Module()
            encoder.downscale.conv = activated(c, nn.Conv2d(c, c + 128, 2, stride=2, bias=False))
            decoder.upscale = nn.Module()
            decoder.upscale.conv = activated(c + 128, nn.ConvTranspose2d(c + 128, c, 2, stride=2, bias=False))
            decoder.tfc_tdf = TfcTdf(2 * c, c, bins)
            self.encoder_blocks.append(encoder)
            self.decoder_blocks.insert(0, decoder)
        self.bottleneck_block = TfcTdf(768, 768, 8)
        self.final_conv = nn.Sequential(nn.Conv2d(144, 128, 1, bias=False), nn.GELU(),
                                        nn.Conv2d(128, 16 * len(STEMS), 1, bias=False))

    def forward(self, audio):
        window = torch.hann_window(2048)
        spec = torch.stft(audio, 2048, 512, window=window, return_complex=True)
        # Stereo, real/imaginary and four frequency subbands form 16 channels.
        mix = torch.view_as_real(spec[:, :1024]).permute(0, 3, 1, 2).reshape(1, 16, 256, 256)
        first = self.first_conv(mix)
        x = first.transpose(-1, -2)
        skips = []
        for block in self.encoder_blocks:
            x = block.tfc_tdf(x)
            skips.append(x)
            x = block.downscale.conv(x)
        x = self.bottleneck_block(x)
        for block in self.decoder_blocks:
            x = block.upscale.conv(x)
            x = block.tfc_tdf(torch.cat((x, skips.pop()), 1))
        x = self.final_conv(torch.cat((mix, x.transpose(-1, -2) * first), 1))
        real, imag = x.reshape(-1, 2, 1024, 256).unbind(1)
        spec = F.pad(torch.complex(real, imag), (0, 0, 0, 1))
        return torch.istft(spec, 2048, 512, window=window, length=CHUNK).reshape(len(STEMS), 2, CHUNK)


def load(path):
    # Rust verifies the complete SHA-256 before every run. Only accept tensors.
    state = torch.load(str(path / WEIGHTS), map_location="cpu", weights_only=True, mmap=True)
    with torch.device("meta"):
        model = DrumSep()
    model.load_state_dict(state, strict=True, assign=True)
    return model.eval()


@torch.inference_mode()
def write(model, wav, rate, frames, selected, out):
    if not torch.isfinite(wav).all():
        raise ValueError("Invalid drum input")
    names = [name for name in STEMS if name in selected]
    indices = [STEMS.index(name) for name in names]
    # Overlap-add at the original rate. Bound scratch memory independently of
    # song length and write only the requested outputs. A 740 ms stride lands
    # on an exact sample at 44.1, 48, 88.2 and 96 kHz.
    stride = RATE * 74 // 100
    size = CHUNK * rate // RATE
    fade = torch.hann_window(size).clamp_min_(1e-5)
    accum = torch.zeros(len(names), 2, size)
    weight = torch.zeros(size)
    length = wav.shape[-1]
    # Center short clips. Give long clips extra edge context and avoid
    # unnecessary passes once the final window covers the end.
    start = min(0, max(-stride, (length - CHUNK) // 2))
    written = 0
    percent = 0
    print("drum-percent 0", flush=True)
    with ExitStack() as stack:
        files = [stack.enter_context(sf.SoundFile(out / (name + ".wav"), "w", rate, 2,
                                                  subtype="FLOAT")) for name in names]
        while written < frames:
            block = wav[:, max(start, 0):start + CHUNK]
            pad = max(0, -start)
            block = F.pad(block, (pad, CHUNK - pad - block.shape[-1]))
            offset = round(start * rate / RATE)
            skip = written - offset
            n = size - skip
            if block.abs().max() > 0:
                estimate = model(block)[indices]
                estimate = convert_audio(estimate, RATE, rate, 2)
                if not torch.isfinite(estimate).all():
                    raise ValueError("Invalid separated drum audio")
                n = min(n, estimate.shape[-1] - skip)
                accum[..., :n] += estimate[..., skip:skip+n] * fade[skip:skip+n]
            weight[:n] += fade[skip:skip+n]
            start += stride
            end = min(frames, max(0, round(start * rate / RATE)))
            if offset + size >= frames + round(0.1 * rate) or length <= CHUNK:
                end = frames
            count = end - written
            for file, track in zip(files, accum):
                file.write((track[:, :count] / weight[:count].clamp_min(1e-5)).T.numpy())
            if end < frames and count:
                accum = F.pad(accum[..., count:], (0, count))
                weight = F.pad(weight[count:], (0, count))
            written = end
            if end * 100 // frames > percent:
                percent = end * 100 // frames
                print(f"drum-percent {percent}", flush=True)
