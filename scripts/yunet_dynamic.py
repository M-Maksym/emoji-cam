#!/usr/bin/env python3
"""Produce assets/models/face_detection_yunet_2023mar_dyn.onnx: YuNet with
dynamic input height/width.

The OpenCV Zoo export declares a fixed 1x3x640x640 input although every
Reshape uses -1 and every Resize uses scale factors, so the network itself
works at any size that is a multiple of 32. Running at 320 wide instead of
640x640 cuts face-detection cost ~4x on weak CPUs (see DECISIONS.md).

    python3 -m pip install onnx
    python3 scripts/yunet_dynamic.py
"""
import os
import sys

import onnx

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "assets", "models", "face_detection_yunet_2023mar.onnx")
DST = os.path.join(ROOT, "assets", "models", "face_detection_yunet_2023mar_dyn.onnx")

if not os.path.exists(SRC):
    sys.exit(f"{SRC} missing: run scripts/fetch_models first")

m = onnx.load(SRC)
inp = m.graph.input[0]
dims = inp.type.tensor_type.shape.dim
dims[2].ClearField("dim_value")
dims[2].dim_param = "height"
dims[3].ClearField("dim_value")
dims[3].dim_param = "width"
for out in m.graph.output:
    d = out.type.tensor_type.shape.dim
    d[1].ClearField("dim_value")
    d[1].dim_param = "anchors_" + out.name
del m.graph.value_info[:]
onnx.checker.check_model(m)
onnx.save(m, DST)
print(f"wrote {DST}")
