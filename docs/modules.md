# Add a computation module

First decide whether the change is a text representation, a new model family or a graph operator.

## Text features

For another input representation, use the existing paths in `src/network.rs`. Extend the kind check, input shape and sparse feature extraction together. Choose a deterministic normalization, document it and test Unicode boundaries, empty input and repeated features. Keep old feature definitions stable so saved weights retain their meaning. Supply an English and Russian choice in the expert wizard and update the expert description in the inspector.

If the feature should participate in dense mixtures, update the feature mapping and work estimate in `src/network/mixture.rs`. Check the joint objective against finite differences as well as the standalone classifier. When a model cannot be used in a mixture, reject it explicitly before training.

## Models

The current `Expert` stores a concrete `Network`. Before introducing another family, define its serialization discriminator and a versioned migration for format 1. Provide validated loading, independent training or an explicit inference-only contract, prediction, label order, state persistence and memory accounting. A classifier must return finite probabilities in label order with unit sum. A numeric expert declares sorted input and output fields and their scale. A text generator declares an explicit bounded output vocabulary and termination rule. The current model family uses a shared variable-width FP32 projection and independently stored optimizer state. Validate CPU and GPU gradients and all serialized dimensions.

Keep file dialogs and rendering outside model code. Run costly operations through the service layer. Define resource limits and a cancellation boundary that leaves the last completed update valid.

## Graph nodes

Add the node kind and its fields to `src/graph.rs`. For typed flows update the planner and executor in `src/graph/flow.rs` as well. Specify the input value type, output value type, fan-in, fan-out and inactive-branch behavior. Update draft validation, executable validation, evaluation and the execution trace in one patch. Define ports, templates and connection checks in `ui/graph-model.js`. Add the node and its controls in `ui/builder.js`. Keep the revision and result lifecycle in `ui/view-model.mjs` and translate new errors in `ui/messages.mjs`.

Add a numerical integration test using a hand-computable example. Include malformed shapes, incompatible inputs, serialization and unreachable or cyclic topology tests. Run [the standard checks](../CONTRIBUTING.md). If a new template is involved, regenerate and review the shared fixture.
