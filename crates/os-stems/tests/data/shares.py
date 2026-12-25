# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

# Makes shares.onnx, a stand-in for HTDemucs with the same names, shapes and 16-bit weights. Every stem's spectrum is a
# share of the spectrum it is handed, its waveform a share of the mix. The spectrum the file makes itself is nonsense.
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

FRAMES = 343980
SPECTRUM = [1, 4, 2048, 336]


def weights(name, values, *shape):
    return numpy_helper.from_array(np.array(values, np.float16).reshape(shape), name)


def integers(name, values):
    return numpy_helper.from_array(np.array(values, np.int64), name)


node = helper.make_node
nodes = [
    node("ReduceMean", ["mix"], ["mean"], axes=[1, 2], keepdims=1),
    node("Unsqueeze", ["mean", "one"], ["mean4"]),
    node("Expand", ["mean4", "size"], ["nonsense"]),
    node("Reshape", ["nonsense", "size"], ["/Reshape_2_output_0"]),
    node("Cast", ["/Reshape_2_output_0"], ["/Cast_1_output_0"], to=TensorProto.FLOAT),
    node("Cast", ["spectral16"], ["spectral"], to=TensorProto.FLOAT),
    node("Cast", ["direct16"], ["direct"], to=TensorProto.FLOAT),
    node("Unsqueeze", ["/Cast_1_output_0", "one"], ["spectrum5"]),
    node("Mul", ["spectrum5", "spectral"], ["/Add_3_output_0"]),
    node("Unsqueeze", ["mix", "one"], ["mix4"]),
    node("Mul", ["mix4", "direct"], ["/Add_4_output_0"]),
    node("ReduceMean", ["/Add_3_output_0"], ["level"], axes=[2, 3, 4], keepdims=0),
    node("Unsqueeze", ["level", "ends"], ["level4"]),
    node("Add", ["/Add_4_output_0", "level4"], ["stems"]),
]
graph = helper.make_graph(
    nodes,
    "shares",
    [helper.make_tensor_value_info("mix", TensorProto.FLOAT, [1, 2, FRAMES])],
    [helper.make_tensor_value_info("stems", TensorProto.FLOAT, [1, 4, 2, FRAMES])],
    [
        weights("spectral16", [0.25, -0.5, 1.0, 0.125], 1, 4, 1, 1, 1),
        weights("direct16", [0.5, 0.25, -0.75, 0.0625], 1, 4, 1, 1),
        integers("one", [1]),
        integers("ends", [2, 3]),
        integers("size", SPECTRUM),
    ],
)
model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)], ir_version=8)
onnx.checker.check_model(model, full_check=True)
onnx.save(model, sys.argv[1])
