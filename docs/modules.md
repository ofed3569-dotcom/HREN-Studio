# Add a computation module

First decide whether the change is a text representation, a new model family or a graph operator.

## Text features

For another input representation, use the existing paths in `src/network.rs`. Extend the kind check, input shape and sparse feature extraction together. Choose a deterministic normalization, document it and test Unicode boundaries, empty input and repeated features. Keep old feature definitions stable so saved weights retain their meaning. Supply an English and Russian choice in the expert wizard and update the expert description in the inspector.

If the feature should participate in dense mixtures, update the feature mapping and work estimate in `src/network/mixture.rs`. Check the joint objective against finite differences as well as the standalone classifier. When a model cannot be used in a mixture, reject it explicitly before training.

## Models

The current `Expert` stores a concrete `Network`. Model versions are independent of project format 1. Legacy single-hidden-layer dense tanh networks retain model version 1. Version 2 explicitly stores an architecture with family, activation and hidden widths. Before introducing another family, define its discriminator and a compatible loading and validation strategy. Provide validated loading, independent training or an explicit inference-only contract, prediction, label order, state persistence and memory accounting. A classifier must return finite probabilities in label order with unit sum. A numeric expert declares sorted input and output fields and their scale. A text generator declares an explicit bounded output vocabulary and termination rule. The supported model families share FP32 layer layouts and independently stored optimizer state. Extend `src/network/architecture.rs` for shape validation, checked parameter offsets, estimates and activation definitions. Update both the CPU forward and backward paths in `src/network.rs` and the GPU layer descriptors, dispatch and shaders in `src/network/gpu.rs` and `src/network/training.hlsl`. The first layer is input-major and subsequent layers output-major, with weights followed by biases for each layer. Keep legacy offsets and deterministic initialization stable. Parameter arrays use the bounded serializers in `src/network/packed.rs`; large arrays are encoded as little-endian FP32 base64 strings. Validate finite-difference gradients, CPU/GPU agreement, serialization and all resource limits.

Resource estimates and admission live in `src/studio/capacity.rs` and GPU allocation planning in `src/network/device.rs`. The UI offers architecture and size during creation, with an explicit estimated fit and resource-based suggestion. Preserve these checks when introducing new dimensions or operators.

Keep file dialogs and rendering outside model code. Run costly operations through the service layer. Define resource limits and preserve the transactional epoch boundary. Check cancellation within CPU groups and GPU physical chunks. A cancelled independent epoch retains the preceding completed epoch and optimizer state. Auto can retry a device-specific failure on CPU from an unchanged state.

## Graph nodes

Add the node kind and its fields to `src/graph.rs`. For typed flows update the planner and executor in `src/graph/flow.rs` as well. Specify the input value type, output value type, fan-in, fan-out and inactive-branch behavior. Account for work across rounds and reply-token caps, and validate the graph and evaluation admission limits. Update draft validation, executable validation, evaluation and the execution trace in one patch. Define ports, templates and connection checks in `ui/graph-model.js`. Add the node and its controls in `ui/builder.js`. Keep the revision and result lifecycle in `ui/view-model.mjs` and translate new errors in `ui/messages.mjs`.

Add a numerical integration test using a hand-computable example. Include malformed shapes, incompatible inputs, serialization and unreachable or cyclic topology tests. Run [the standard checks](../CONTRIBUTING.md). If a new template is involved, regenerate and review the shared fixture.
