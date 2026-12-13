#!/usr/bin/env python3
"""Produce assets/models/emotion-ferplus-8-int8.onnx from the original FER+ model.

FER+ is 35 MB of fp32 weights (mostly fully-connected layers); ONNX Runtime
keeps ~90 MB resident for it, which breaks the 250 MB RAM budget on weak
laptops. Dynamic int8 weight quantization of the MatMul/Gemm layers cuts that
by ~4x with no visible change in predictions (see DECISIONS.md).

    python3 -m pip install onnx onnxruntime
    python3 scripts/quantize_ferplus.py

The result is committed to the repository; this script documents how it was made.
"""
import os
import sys

from onnxruntime.quantization import QuantType, quantize_dynamic
from onnxruntime.quantization.shape_inference import quant_pre_process

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "assets", "models", "emotion-ferplus-8.onnx")
PRE = os.path.join(ROOT, "assets", "models", "emotion-ferplus-8.pre.onnx")
DST = os.path.join(ROOT, "assets", "models", "emotion-ferplus-8-int8.onnx")

if not os.path.exists(SRC):
    sys.exit(f"{SRC} missing: run scripts/fetch_models first")

quant_pre_process(SRC, PRE, skip_symbolic_shape=True)
# Only MatMul/Gemm: the fully-connected layers hold almost all weights;
# convolutions stay fp32 (ConvInteger is slow on CPU and hurts accuracy).
quantize_dynamic(PRE, DST, weight_type=QuantType.QInt8, op_types_to_quantize=["MatMul", "Gemm"])
os.remove(PRE)
print(f"wrote {DST} ({os.path.getsize(DST) / 1e6:.1f} MB)")
