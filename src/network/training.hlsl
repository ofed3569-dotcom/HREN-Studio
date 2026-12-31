// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// DirectCompute 5.0. Rust describes one layer at a time using exact uint
// offsets and sizes in a constant buffer. No layer has a fixed shared-memory
// width. Every dispatch computes independent entries, and dispatch ordering
// separates producers from consumers. All offsets are in float elements.
RWStructuredBuffer<float> weights : register(u0);
RWStructuredBuffer<float> activations : register(u1);
RWStructuredBuffer<float> adjoints : register(u2);
RWStructuredBuffer<float> gradients : register(u3);

cbuffer LayerDispatch : register(b0) {
    uint rows, inputs, outputs, weight_offset;
    uint bias_offset, input_offset, output_offset, activated_offset;
    uint adjoint_offset, delta_offset, previous_adjoint_offset, flags;
    uint item_start, item_count, reserved0, reserved1;
};

static const uint INPUT_MAJOR = 1;
static const uint RESIDUAL = 2;
static const uint LINEAR = 0;
static const uint TANH = 1;
static const uint RELU = 2;
static const uint LEAKY_RELU = 3;

uint weight_address(uint input_index, uint output_index) {
    return weight_offset + ((flags & INPUT_MAJOR) != 0
        ? input_index * outputs + output_index
        : output_index * inputs + input_index);
}

float activate(float z) {
    uint kind = flags >> 2;
    if (kind == TANH) {
        // Avoid exp(large positive) and cancellation near zero.
        float e = exp(-2.0 * abs(z));
        return abs(z) < 0.01 ? z * (1.0 - z*z / 3.0) : sign(z) * (1.0 - e) / (1.0 + e);
    }
    if (kind == RELU) return max(0.0, z);
    if (kind == LEAKY_RELU) return z > 0.0 ? z : 0.01 * z;
    return z;
}

float derivative(float a) {
    uint kind = flags >> 2;
    if (kind == TANH) return 1.0 - a*a;
    if (kind == RELU) return a > 0.0 ? 1.0 : 0.0;
    if (kind == LEAKY_RELU) return a > 0.0 ? 1.0 : 0.01;
    return 1.0;
}

[numthreads(128,1,1)]
void project(uint3 thread : SV_DispatchThreadID) {
    if (thread.x >= item_count) return;
    uint index = item_start + thread.x;
    uint row = index / outputs;
    uint output_index = index % outputs;
    precise float z = weights[bias_offset + output_index];
    [loop] for (uint j = 0; j < inputs; ++j) {
        z += activations[input_offset + row * inputs + j] * weights[weight_address(j, output_index)];
    }
    // Keep an invalid affine result visible to the checked host readback.
    // A saturating activation must not conceal overflow.
    float a = isfinite(z) ? activate(z) : z;
    activations[activated_offset + index] = a;
    [branch] if ((flags & RESIDUAL) != 0) {
        precise float y = a + activations[input_offset + row * inputs + output_index];
        activations[output_offset + index] = y;
    }
}

// Convert the adjoint of the layer output to the derivative with respect to
// its affine preactivation. A residual layer retains its original adjoint
// for the identity path as well as this activation-adjusted derivative.
[numthreads(128,1,1)]
void activation_delta(uint3 thread : SV_DispatchThreadID) {
    if (thread.x >= item_count) return;
    uint index = item_start + thread.x;
    float a = activations[activated_offset + index];
    precise float d = adjoints[adjoint_offset + index] * derivative(a);
    adjoints[delta_offset + index] = d;
}

// Compute W^T dz for the preceding layer, adding the output adjoint for a
// residual identity connection. The identity derivative does not include
// the derivative of this layer's nonlinear activation.
[numthreads(128,1,1)]
void propagate(uint3 thread : SV_DispatchThreadID) {
    if (thread.x >= item_count) return;
    uint index = item_start + thread.x;
    uint row = index / inputs;
    uint input_index = index % inputs;
    precise float d = 0.0;
    [branch] if ((flags & RESIDUAL) != 0) {
        d = adjoints[adjoint_offset + row * outputs + input_index];
    }
    [loop] for (uint c = 0; c < outputs; ++c) {
        d += adjoints[delta_offset + row * outputs + c] * weights[weight_address(input_index, c)];
    }
    adjoints[previous_adjoint_offset + index] = d;
}

// One thread per parameter sums examples in a fixed order. No floating-point
// atomics or layer-specific weight transposition is required.
[numthreads(128,1,1)]
void reduce_gradients(uint3 thread : SV_DispatchThreadID) {
    if (thread.x >= item_count) return;
    uint index = item_start + thread.x;
    uint weight_count = inputs * outputs;
    uint input_index = 0;
    uint output_index;
    bool bias = index >= weight_count;
    if (bias) {
        output_index = index - weight_count;
    } else if ((flags & INPUT_MAJOR) != 0) {
        input_index = index / outputs;
        output_index = index % outputs;
    } else {
        input_index = index % inputs;
        output_index = index / inputs;
    }
    precise float g = 0.0;
    [loop] for (uint row = 0; row < rows; ++row) {
        float a = bias ? 1.0 : activations[input_offset + row * inputs + input_index];
        g += adjoints[delta_offset + row * outputs + output_index] * a;
    }
    uint address = bias ? bias_offset + output_index : weight_offset + index;
    gradients[address] = g;
}
