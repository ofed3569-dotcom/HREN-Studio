# How Studio executes a graph

The Rust package exposes a portable expert engine and a Windows desktop binary. The binary starts a Tao window, embeds WebView2 through Wry and serves bundled assets over a private protocol. There is no local HTTP server. The renderer edits topology and sends a graph snapshot to Rust for validation, inference and saving. It receives model summaries and execution traces. It never evaluates weights.

| Location | Responsibility |
|---|---|
| `src/network.rs` and `src/network/data.rs` | Independent experts, typed CSV/JSON datasets, feature maps, forward and backward passes, Adam and SGD |
| `src/network/architecture.rs` | Validated dense and residual layer layouts, activation functions, parameter and storage estimates |
| `src/network/encoding.rs` | Versioned ordered text features, recent context and feature fingerprints |
| `src/network/packed.rs` | Bounded number-array and compact FP32 parameter serialization |
| `src/studio/vision.rs` and `src/studio/vision/` | Verified checkpoint installation, RGB preprocessing, frozen DeiT inference, patch export and [CLS signal contract](vision.md#token-format) |
| `src/network/device.rs` | Training device selection and actual usage reporting |
| `src/network/gpu.rs` and `src/network/training.hlsl` | Direct3D 11 hardware buffers, shader dispatch, forward projections and parameter gradients |
| `src/network/mixture.rs` | Dense gating, joint objective and gradients |
| `src/replies.rs` | Small class-conditioned next-word generator for the help desk demo |
| `src/studio/evaluation.rs` | Independent expert and graph evaluation, objective metrics and exposure checks |
| `src/studio/goal.rs` | Bounded optimization of the executed graph against a shared target dataset |
| `src/studio/recovery.rs` | Session checkpoint discovery and selection |
| `src/graph.rs` | Draft validation, legacy classifier execution and dispatch to the typed flow |
| `src/graph/flow.rs` | Named numeric and text frames, graph planning, recurrent memory and traces |
| `src/project/demos.rs` | Independently initialized expert plans and sample topologies |
| `src/project.rs` | Versioned documents, validation, size checks and replacement saves |
| `src/project/learning.rs` | Bounded training and validation exposure, persisted quality measurements |
| `src/studio.rs` | Application entry point, concurrency and shutdown |
| `src/studio/request.rs` | Command names and argument validation |
| `src/studio/session.rs` | Current project, open, save, recent files and recovery |
| `src/studio/experts.rs` | Changes to the expert list and import or export |
| `src/studio/capacity.rs` | Architecture and dataset resource estimates, admission and size suggestions |
| `src/studio/training.rs` | Training, progress, stop requests and checkpoints |
| `src/studio/learning.rs` | Self-supervised targets, grouped splits, vocabulary and work-based profiles |
| `src/studio/web.rs`, `visual.rs`, `video.rs` | Bounded local/HTTPS source readers, caption extraction, and visual or temporal feature preparation |
| `src/system.rs` | Working set, available RAM and adapter descriptions |
| `src/desktop.rs` | Windows shell, local origin, dialogs and off-thread request dispatch |
| `src/compat.rs` | Optional trusted native inference worker, outside the editable flow |
| `ui/view-model.mjs` | Presentation state, draft settings, commands, results and active nodes |
| `ui/graph-model.js` | Topology edits, templates, port checks, layout and undo history |
| `ui/desktop-api.mjs` | Request transport and bundled license resources |
| `ui/views.mjs` and `ui/messages.mjs` | Screen markup and localized messages |
| `ui/app.js` and `ui/builder.js` | Bindings, focus, dialogs, canvas gestures and inspector |

## Model, view and view model

The desktop UI follows MVVM with explicit event bindings. The model lives in Rust. It owns datasets, weights, validation, execution and persisted state. The browser has an editable graph and lightweight summaries of the experts. It does not keep a second copy of the networks.

When someone presses **Run test**, the view passes the query to `StudioViewModel`. Its injected request function sends the graph and comparison selection to the desktop adapter. The Rust service checks the graph and evaluates it on a worker thread. The view model accepts a result only if the query, selection and graph revision still match. The view renders the scores and highlights the executed nodes. Editing the graph clears the old highlights.

File and expert commands execute one at a time. Saving takes a snapshot so that edits made during a save remain marked as unsaved. Training progress and cancellation do not wait on the session lock. A file picker can be replaced by a test implementation of `Files`. Node tests use an in-memory request function to exercise the view model without a browser. Rust tests check computation and file behavior separately. The in-process Windows preview covers the complete path.

## Model architecture and independent training

A model declares its input and output contracts, hidden layer widths, family and activation. Dense MLPs have 1–32 hidden layers, each with a width from 1 to 32,768. Residual MLPs use at least two equal-width hidden layers. The first hidden layer is a dense input projection. Each later residual layer adds its activated transformation to the previous layer's output. Activations can be tanh, ReLU or Leaky ReLU with negative slope 0.01. The output layer provides logits for class or next-token softmax, or a bounded tanh response for numerical regression.

Weights and biases for each layer occupy contiguous segments. The first matrix is input-major for sparse input projection, and later matrices are output-major. The same layout applies to the CPU and GPU. Backpropagation proceeds in reverse layer order. Each residual block passes the upstream derivative through its identity connection in addition to the derivative through its activated transformation. Given dimensions \(n_0,\ldots,n_{L+1}\) including input and output, there are \(\sum_{i=1}^{L+1} n_i(n_{i-1}+1)\) trainable parameters, with a ceiling of 33,554,432 per model.

Before creating or continuing a model, the wizard requests resource estimates from Rust. For new models it can recommend fitting layer dimensions within the user's selected family and activation, using a parameter-row work target and the available RAM, GPU and file-size budgets. The user can set a different supported architecture and check the new estimate. The existing model's architecture is fixed for its weight set. See [training settings and resource estimates](training.md#network-and-training-settings).

## Values and execution

A graph contains at most 96 nodes and 256 edges. Node coordinates have no numerical effect. A project may store a draft with open ports. Before running, Rust checks graph structure, training status, connections and type contracts. There must be exactly one input and one output. Each selected node must participate in the computation. A model can appear once in a graph and feed several consumers.

### Typed HREN flows

A graph with a signal expert, text generator, merge operator or memory node uses the flow executor. A flow can also be selected explicitly by its rounds field. A frame carries a set of named finite numeric values and optionally text. The input terminal accepts raw text or a JSON object of normalized named values with an optional text field.

| Node | Operation |
|---|---|
| Input | Supplies external text or numerical fields. |
| Expert | Receives its declared inputs from incoming active frames. Text models use wired text; numerical models select the required named values. It produces model output values or learned generated text up to the configured token cap. |
| Merge | Combines disjoint named fields and at most one text value. Duplicate active channels are invalid. |
| Mean / vote | Combine compatible named numerical outputs or categorical probability distributions. Voting requires a categorical distribution. |
| Router | A keyword in the incoming text selects a branch; the selected frame passes onward. |
| Memory | Delays its single incoming numerical expert output by one round. The named fields start at zero. |
| Output | Returns the resulting fields or text. Multiple disjoint incoming frames can be combined. |

Each edge supplies the actual value of its source. External features enter an expert through its connected inputs. Static contracts are checked at graph validation. The input terminal's actual JSON fields are validated on each request. Multiple input sources may supply distinct fields to one expert. Explicit compatible aggregation is required for duplicate field names.

The executor removes only the edges that update memory before sorting the combinational graph. An instantaneous directed cycle is rejected. All memories read the previous round's snapshot and update together after execution. Each request begins with zero memory and executes 1–16 rounds (memory requires at least two). An inactive upstream expert supplies no frame at the next round. The trace records each activation and its round; parameters are counted once per active expert across the request. Long trace text is clipped with an indicator while the actual transmitted value and final output are preserved.

The optional graph field `reply_tokens` limits each generative expert to 1–64 decoded tokens (default 64). The Builder exposes **Reply tokens** when a graph contains a reply expert. The flow planner limits estimated work to 4 billion parameter passes, including all rounds and the configured maximum reply length. The flow evaluator admits up to 256 test rows. A cumulative budget of 4 billion estimated parameter passes covers the evaluated graph variants and rows, including legacy classifier evaluations. Trace construction has a separate 8 MiB budget. These admission limits bound work and memory during local execution.

A typed numerical value can be a predicted quantity or a component of a supervised interface, such as a score produced by a different expert. Each model learns its own supervised mapping. Independent training updates only the selected expert. Graph execution uses the current weights; it does not propagate training gradients through the entire recurrent graph. The original flat mixture option provides joint optimization for compatible text classifiers. The [demo and CSV contracts](hren-flow.md) illustrate a composed four-expert recurrent task and a learned two-expert text pipeline.

### Original classifier graphs

The earlier project format and classifier graph semantics remain supported. Their acyclic probability executor requires exact class order and executes each active node once.

| Node | Behavior |
|---|---|
| Input | Makes the request text available to one or more downstream nodes. |
| Expert | Produces a probability vector from the original text. When preceded by a prediction, it averages its own vector and that prediction with equal weights. |
| Router | Matches a case-insensitive substring in the input text. Port 0 carries a match and port 1 carries all other requests. Only one branch runs. |
| Aggregator | Takes at least two incoming connections. Computes a mean or a vote distribution over active incoming predictions. A trained dense mixture uses gate weights on a flat parallel graph. Skips inactive branches. |
| Output | Returns the vector on its only incoming edge. |

A prediction is a finite vector in sorted label order. An arithmetic mean assigns equal weight to each active incoming edge. Voting assigns one vote to the most likely class on each edge. If that edge has several top classes, they split the vote. The output divides by the number of active edges. A share of votes is distinct from a calibrated probability. Exact ties at the output are shown together.

### What changes between templates

For three expert predictions *a*, *b* and *c*, parallel averaging yields *(a + b + c) / 3*. A sequential chain computes *(a + b) / 2* and then averages that result with *c*. This gives *a/4 + b/4 + c/2*. The three-expert hierarchical template gives the same weights by grouping the first two experts, then combining that group with the last expert. The traces differ. With more experts the grouping also affects the weights.

The routed template uses the first two eligible experts. Select its router to edit the keyword. Matching is a deterministic string rule. Choosing a classifier downstream of another classifier does not pass its hidden layer. Templates begin with independent models. Joint optimization requires an explicit action on a parallel aggregator. No operator merges network weights or transfers a hidden state. These original templates use the acyclic probability executor. The typed HREN flow has explicit intermediate signals and optional recurrent memory.

### Dense mixture and gate

For a flat parallel graph of compatible text classifiers the optional neural gate reads the same input as the classifiers. The gate uses a single 32-unit tanh hidden layer. Participating classifiers can have different supported dense or residual architectures and must share the same ordered labels. The gate's softmax returns a coefficient `g_i(x)` for each expert. The aggregator computes `p(y|x) = sum_i g_i(x) p_i(y|x)`. Expert IDs are sorted before fitting so that moving or reordering nodes cannot change the gate mapping. Inference records the raw predictions and gate weights separately. All members run. The keyword router is the operation that skips a branch.

The [joint optimizer](../src/network/mixture.rs) minimizes negative log likelihood. For the true class, the posterior responsibility is `r_i = g_i p_i / sum_j g_j p_j`. The implementation uses log probabilities and log-sum-exp. The gate logit gradient is `g_i - r_i`. The expert logit gradient is its softmax cross-entropy gradient multiplied by `r_i`. Tests compare these gradients and selected hidden and output weights to finite differences. The [training guide](training.md) explains the bounds, data pooling and cancellation behavior.

### Local help desk replies

For graphs using the demo labels, **Help desk chat · demo** maps each message to a class and generates a brief tip. A second network trains on first use using 12 built-in English and Russian reply sequences. It predicts one of 36 tokens at a time, conditioned on the class, language, a topic-specific keyword cue, position and the preceding two words. Decoding selects the highest scoring permitted token for the topic and language. It requires an end token within a 16-word bound. The model has 9,412 parameters. The displayed time includes initial training on first use. Later requests reuse the network in memory.

The chat displays recent messages but classifies each one independently. The examples describe generic support actions. There is no order database, personal account access or general-purpose language understanding. Other language models use the optional worker.

### Parameter and memory accounting

The run summary counts the distinct trainable parameters in selected graph nodes. The active count includes the executed experts and any gate used by the graph. Unused experts in the project and any separate baseline prediction are excluded. For the demo the sizes are 8,323, 8,323 and 16,515, or 33,161 in total. Routing can reduce the active count while the models stay in host memory. A dense mixture counts all its classifiers and its neural gate. The reply UI shows the generator parameter count separately.

The Experts view reports the byte size of weights and optimizer arrays. Playground reports the Rust process working set after inference, excluding separate WebView2 and inference processes. The timer covers graph validation, active predictions and combination. It excludes the separate comparison run, serialization and rendering. Training reports completed epochs, processed rows within an independent epoch, measured running mean loss and elapsed time. Remaining time extrapolates from completed epochs and the processed fraction of the current epoch. The optional GPU training path uses DirectCompute with a hardware adapter. It compiles embedded Shader Model 5 kernels locally. The Rust job owns a device context and dynamically sized buffers for weights, activations, deltas and parameter gradients, a readback staging buffer and a 64-byte descriptor buffer. It reuses compatible allocations across epochs and models, and resizes for a larger shape as needed. Each resource is limited to 128 MiB. The physical chunk contains at most 256 rows and can be smaller according to available memory and the parameter-row work ceiling (536,870,912). All physical chunks within an optimizer group contribute to the same update. Each dispatch uses tiles with checked thread ranges and up to 65,535 groups of 128 threads. Parameter gradients are reduced in row order. The CPU computes classifier softmax or bounded regression outputs, the stable loss and its output derivatives, then applies the same SGD or Adam update on both training paths. Hardware adapter discovery and memory admission use DXGI without vendor-specific requirements. Compatible integrated adapters may use shared memory. Studio's trainable experts execute inference on CPU. [Training device and memory accounting](training.md#training-device).

The [Windows installer](installation.md) uses a separate local identity helper. The desktop, model format and portable archive do not require a certificate.

## Persistence and local execution

A project uses UTF-8 JSON with `format: 1`. Older files without optional variants, learned gate, width, named signal or rounds fields load with their original interpretation. A missing width in a version 1 model means 32. Legacy single-hidden-layer dense tanh models with widths 32, 64, 128 and 256 retain their version 1 serialized parameters and computations. Other architectures use model version 2 with an explicit architecture specification. Parameter arrays above 197,120 elements are stored in lossless `f32le:` base64 strings; smaller arrays retain the JSON number representation. Older Studio releases use strict deserialization and can reject files with new model or graph fields. Keep an original copy before editing it with the newer release. Every expert stores its own model, data, configuration and remaining epochs. The graph records node identifiers, model references, positions, operator settings and directed edges. Project reads are limited to 2 GiB and individual exported expert files to 640 MiB. Escaped training data in a project is limited to 20 MiB. The service checks resource and storage estimates before allocating or training a new architecture, and validates loaded models and graphs before replacing the current session. A save writes and synchronizes a temporary file in the same directory before replacing the destination. No guarantee is made against media failure.

During training the service works on a candidate project. An independent epoch updates a transactional model copy, checking stop requests within groups and physical GPU chunks. A stop discards the partial epoch and saves the last completed epoch, including the current random generator and optimizer state. Auto can retry a failed GPU epoch on CPU from the unchanged prior state. Joint training commits the selected classifiers and gate together after the entire operation succeeds. Canceling a joint run discards its candidate, and Auto can retry it from the original starting state. User-requested project saves remain separate. The model export excludes training rows and graph data. Session checkpoints, local settings, the browser profile and recent file list stay in the user's local application data.

The [optional worker](local-worker.md) implements a separate text-generation and multiple-choice protocol. Its fixed models, GPU restrictions and memory costs do not apply to the bundled classifiers.
