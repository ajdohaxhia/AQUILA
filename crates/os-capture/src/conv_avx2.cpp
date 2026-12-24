/*
 * Copyright (C) 2026 Michael Lane
 * SPDX-License-Identifier: GPL-3.0-or-later
 * This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio
 */

// Distinct symbols for this translation unit's CPU-specific Eigen instantiations.
#define Eigen MlNamAvx2Eigen
#include <Eigen/Dense>
#undef Eigen

extern "C" void ml_nam_conv3_avx2(const float* const inputs[3], const float* const weights[3],
                                  float* output, int frames, int channels) {
    using namespace MlNamAvx2Eigen;
    Map<MatrixXf> result(output, channels, frames);
    result.noalias() = Map<const MatrixXf>(weights[0], channels, channels) *
                       Map<const MatrixXf>(inputs[0], channels, frames);
    for (int tap = 1; tap < 3; ++tap)
        result.noalias() += Map<const MatrixXf>(weights[tap], channels, channels) *
                            Map<const MatrixXf>(inputs[tap], channels, frames);
}

extern "C" void ml_nam_project_avx2(const float* input, int in_channels, int in_stride, const float* weights,
                                    float* output, int out_channels, int frames) {
    using namespace MlNamAvx2Eigen;
    Map<MatrixXf> result(output, out_channels, frames);
    result.noalias() = Map<const MatrixXf>(weights, out_channels, in_channels) *
                       Map<const MatrixXf, Unaligned, OuterStride<>>(input, in_channels, frames, OuterStride<>(in_stride));
}

extern "C" void ml_nam_tanh_avx2(float* data, long count) {
    MlNamAvx2Eigen::Map<MlNamAvx2Eigen::ArrayXf> values(data, count);
    values = values.tanh();
}
