"""Optional ONNX Runtime CPU inference experiment using a tiny synthetic Add graph.

Requires numpy and onnxruntime. No dependency is added to LLIR itself.
"""
import json
import statistics
import time

import numpy as np
import onnxruntime as ort


def varint(n):
    out = bytearray()
    while n > 127:
        out.append((n & 127) | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def number(field, value):
    return varint(field << 3) + varint(value)


def blob(field, value):
    if isinstance(value, str):
        value = value.encode()
    return varint((field << 3) | 2) + varint(len(value)) + value


def value_info(name):
    shape = blob(1, number(1, 4))
    tensor = number(1, 1) + blob(2, shape)  # FLOAT, shape [4]
    return blob(1, name) + blob(2, blob(1, tensor))


def model():
    node = blob(1, "a") + blob(1, "b") + blob(2, "out") + blob(4, "Add")
    graph = (blob(1, node) + blob(2, "llir_add") + blob(11, value_info("a"))
             + blob(11, value_info("b")) + blob(12, value_info("out")))
    return number(1, 8) + blob(7, graph) + blob(8, number(2, 13))


def main():
    a = np.array([1, -2, 0, 8], dtype=np.float32)
    b = np.array([3, 4, -1, 0], dtype=np.float32)
    start = time.perf_counter()
    session = ort.InferenceSession(model(), providers=["CPUExecutionProvider"])
    startup = (time.perf_counter() - start) * 1000
    samples = []
    for _ in range(100):
        start = time.perf_counter()
        output = session.run(["out"], {"a": a, "b": b})[0]
        samples.append((time.perf_counter() - start) * 1000)
        np.testing.assert_array_equal(output, a + b)
    print(json.dumps({"runtime": ort.__version__, "provider": session.get_providers(),
                      "model_bytes": len(model()), "startup_ms": startup,
                      "median_run_ms": statistics.median(samples),
                      "samples": len(samples), "parity": True}, indent=2))


if __name__ == "__main__":
    main()
