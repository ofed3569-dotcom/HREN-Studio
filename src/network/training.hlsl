// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// DirectCompute 5.0. One buffer holds a four-word header, the packed Rust
// parameters, dense examples, hidden units, logits/deltas, hidden deltas
// and a parameter gradient. See Shape in gpu.rs. All offsets are in floats.
RWStructuredBuffer<float> values : register(u0);

struct Shape {
    uint count, inputs, classes, params;
    uint bh, wo, bo, x, h, outp, dh, grad;
};

Shape layout() {
    Shape s;
    s.count = (uint)values[0];
    s.inputs = (uint)values[1];
    s.classes = (uint)values[2];
    s.params = (uint)values[3];
    s.bh = 4 + 32 * s.inputs;
    s.wo = s.bh + 32;
    s.bo = s.wo + 32 * s.classes;
    s.x = 4 + s.params;
    s.h = s.x + s.inputs * s.count;
    s.outp = s.h + 32 * s.count;
    s.dh = s.outp + s.classes * s.count;
    s.grad = s.dh + 32 * s.count;
    return s;
}

groupshared float unit[32];

[numthreads(64,1,1)]
void project(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Shape s = layout();
    uint row = group.x;
    if (lane < 32) {
        precise float z = values[s.bh + lane];
        [loop] for (uint j = 0; j < s.inputs; ++j) {
            z += values[s.x + row * s.inputs + j] * values[4 + j * 32 + lane];
        }
        // Avoid exp(large positive) and cancellation near zero.
        float e = exp(-2.0 * abs(z));
        float a = abs(z) < 0.01 ? z * (1.0 - z*z / 3.0) : sign(z) * (1.0 - e) / (1.0 + e);
        unit[lane] = a;
        values[s.h + row * 32 + lane] = a;
    }
    GroupMemoryBarrierWithGroupSync();
    if (lane < s.classes) {
        precise float score = values[s.bo + lane];
        [unroll] for (uint k = 0; k < 32; ++k)
            score += unit[k] * values[s.wo + lane * 32 + k];
        values[s.outp + row * s.classes + lane] = score;
    }
}

// The host supplies the derivative of the individual or joint loss w.r.t. logits.
[numthreads(32,1,1)]
void backprop(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    Shape s = layout();
    uint row = group.x;
    precise float d = 0.0;
    [loop] for (uint c = 0; c < s.classes; ++c)
        d += values[s.outp + row * s.classes + c] * values[s.wo + c * 32 + lane];
    float a = values[s.h + row * 32 + lane];
    values[s.dh + row * 32 + lane] = d * (1.0 - a*a);
}

// One thread per parameter sums examples in a fixed order. No floating point atomics.
[numthreads(128,1,1)]
void reduce_gradients(uint3 thread : SV_DispatchThreadID) {
    Shape s = layout();
    uint index = thread.x;
    if (index >= s.params) return;
    uint address = index + 4;
    precise float g = 0.0;
    if (address < s.wo) {
        uint h = index % 32;
        [loop] for (uint row = 0; row < s.count; ++row) {
            float x = address < s.bh ? values[s.x + row*s.inputs + index/32] : 1.0;
            g += values[s.dh + row*32 + h] * x;
        }
    } else {
        uint c = address < s.bo ? (address-s.wo)/32 : address-s.bo;
        [loop] for (uint row = 0; row < s.count; ++row) {
            float a = address < s.bo ? values[s.h + row*32 + index%32] : 1.0;
            g += values[s.outp + row*s.classes + c] * a;
        }
    }
    values[s.grad + index] = g;
}
