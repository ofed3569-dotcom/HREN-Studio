// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// DirectCompute 5.0. One buffer holds a five-word header, packed Rust
// parameters, dense examples, hidden units, logits/deltas, hidden deltas
// and a parameter gradient. See Shape in gpu.rs. All offsets are in floats.
RWStructuredBuffer<float> values : register(u0);

struct Shape {
    uint count, inputs, classes, params, width;
    uint bh, wo, bo, x, h, outp, dh, grad;
};

Shape layout() {
    Shape s;
    s.count = (uint)values[0];
    s.inputs = (uint)values[1];
    s.classes = (uint)values[2];
    s.params = (uint)values[3];
    s.width = (uint)values[4];
    s.bh = 5 + s.width * s.inputs;
    s.wo = s.bh + s.width;
    s.bo = s.wo + s.width * s.classes;
    s.x = 5 + s.params;
    s.h = s.x + s.inputs * s.count;
    s.outp = s.h + s.width * s.count;
    s.dh = s.outp + s.classes * s.count;
    s.grad = s.dh + s.width * s.count;
    return s;
}

groupshared float unit[256];

[numthreads(64,1,1)]
void project(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Shape s = layout();
    uint row = group.x;
    [loop] for (uint h = lane; h < s.width; h += 64) {
        precise float z = values[s.bh + h];
        [loop] for (uint j = 0; j < s.inputs; ++j) {
            z += values[s.x + row * s.inputs + j] * values[5 + j * s.width + h];
        }
        // Avoid exp(large positive) and cancellation near zero.
        float e = exp(-2.0 * abs(z));
        float a = abs(z) < 0.01 ? z * (1.0 - z*z / 3.0) : sign(z) * (1.0 - e) / (1.0 + e);
        unit[h] = a;
        values[s.h + row * s.width + h] = a;
    }
    GroupMemoryBarrierWithGroupSync();
    [loop] for (uint c = lane; c < s.classes; c += 64) {
        precise float score = values[s.bo + c];
        [loop] for (uint k = 0; k < s.width; ++k)
            score += unit[k] * values[s.wo + c * s.width + k];
        values[s.outp + row * s.classes + c] = score;
    }
}

// The host supplies the exact derivative of the individual or joint loss
// with respect to the output logits (cross-entropy or bounded regression MSE).
[numthreads(64,1,1)]
void backprop(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Shape s = layout();
    uint row = group.x;
    [loop] for (uint h = lane; h < s.width; h += 64) {
        precise float d = 0.0;
        [loop] for (uint c = 0; c < s.classes; ++c)
            d += values[s.outp + row * s.classes + c] * values[s.wo + c * s.width + h];
        float a = values[s.h + row * s.width + h];
        values[s.dh + row * s.width + h] = d * (1.0 - a*a);
    }
}

// One thread per parameter sums examples in a fixed order. No floating point atomics.
[numthreads(128,1,1)]
void reduce_gradients(uint3 thread : SV_DispatchThreadID) {
    Shape s = layout();
    uint index = thread.x;
    if (index >= s.params) return;
    uint address = index + 5;
    precise float g = 0.0;
    if (address < s.wo) {
        uint h = index % s.width;
        [loop] for (uint row = 0; row < s.count; ++row) {
            float x = address < s.bh ? values[s.x + row*s.inputs + index/s.width] : 1.0;
            g += values[s.dh + row*s.width + h] * x;
        }
    } else {
        uint c = address < s.bo ? (address-s.wo)/s.width : address-s.bo;
        [loop] for (uint row = 0; row < s.count; ++row) {
            float a = address < s.bo ? values[s.h + row*s.width + index%s.width] : 1.0;
            g += values[s.outp + row*s.classes + c] * a;
        }
    }
    values[s.grad + index] = g;
}
