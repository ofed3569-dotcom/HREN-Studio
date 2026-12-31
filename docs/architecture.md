# How Studio executes a graph

The Rust package exposes a portable expert engine and a Windows desktop binary. The binary starts a Tao window, embeds WebView2 through Wry and serves bundled assets over a private protocol. There is no local HTTP server. The renderer edits topology and sends a graph snapshot to Rust for validation, inference and saving. It receives model summaries and execution traces. It never evaluates weights.

| Location | Responsibility |
|---|---|
| `src/network.rs` and `src/network/data.rs` | Independent experts, typed CSV/JSON datasets, feature maps, forward and backward passes, Adam and SGD |
| `src/network/device.rs` | Training device selection and actual usage reporting |
| `src/network/gpu.rs` and `src/network/training.hlsl` | Direct3D 11 hardware buffers, shader dispatch, forward projections and parameter gradients |
| `src/network/mixture.rs` | Dense gating, joint objective and gradients |
| `src/replies.rs` | Small class-conditioned next-word generator for the help desk demo |
| `src/studio/evaluation.rs` | Held-out graph evaluation for categories, numerical outputs and text |
| `src/studio/recovery.rs` | Session checkpoint discovery and selection |
| `src/graph.rs` | Draft validation, legacy classifier execution and dispatch to the typed flow |
| `src/graph/flow.rs` | Named numeric and text frames, graph planning, recurrent memory and traces |
| `src/project/demos.rs` | Independently initialized expert plans and sample topologies |
| `src/project.rs` | Versioned documents, validation, size checks and replacement saves |
| `src/studio.rs` | Application entry point, concurrency and shutdown |
| `src/studio/request.rs` | Command names and argument validation |
| `src/studio/session.rs` | Current project, open, save, recent files and recovery |
| `src/studio/experts.rs` | Changes to the expert list and import or export |
| `src/studio/training.rs` | Training, progress, stop requests and checkpoints |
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

## Values and execution

A graph contains at most 96 nodes and 256 edges. Node coordinates have no numerical effect. A project may store a draft with open ports. Before running, Rust checks graph structure, training status, connections and type contracts. There must be exactly one input and one output. Each selected node must participate in the computation. A model can appear once in a graph and feed several consumers.

### Typed HREN flows

A graph with a signal expert, text generator, merge operator or memory node uses the flow executor. A flow can also be selected explicitly by its rounds field. A frame carries a set of named finite numeric values and optionally text. The input terminal accepts raw text or a JSON object of normalized named values with an optional text field.

| Node | Operation |
|---|---|
| Input | Supplies external text or numerical fields. |
| Expert | Receives its declared inputs from incoming active frames. Text models use wired text; numerical models select the required named values. It produces model output values or learned generated text. |
| Merge | Combines disjoint named fields and at most one text value. Duplicate active channels are invalid. |
| Mean / vote | Combine compatible named numerical outputs or categorical probability distributions. Voting requires a categorical distribution. |
| Router | A keyword in the incoming text selects a branch; the selected frame passes onward. |
| Memory | Delays its single incoming numerical expert output by one round. The named fields start at zero. |
| Output | Returns the resulting fields or text. Multiple disjoint incoming frames can be combined. |

Each edge supplies the actual value of its source. External features enter an expert through its connected inputs. Static contracts are checked at graph validation. The input terminal's actual JSON fields are validated on each request. Multiple input sources may supply distinct fields to one expert. Explicit compatible aggregation is required for duplicate field names.

The executor removes only the edges that update memory before sorting the combinational graph. An instantaneous directed cycle is rejected. All memories read the previous round's snapshot and update together after execution. Each request begins with zero memory and executes 1–16 rounds (memory requires at least two). An inactive upstream expert supplies no frame at the next round. The trace records each activation and its round; parameters are counted once per active expert across the request. Long trace text is clipped with an indicator while the actual transmitted value and final output are preserved.

The plan limits estimated work to 200 million parameter passes, including all rounds and a conservative allowance for up to 64 decoded tokens per generative expert. The flow evaluator admits up to 256 test rows and a cumulative estimate of 500 million parameter passes for the selected variants. Trace construction has a separate 8 MiB budget. These admission limits bound work and memory during local execution.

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

For a flat parallel graph the optional neural gate reads the same input as the classifiers. Its softmax returns a coefficient `g_i(x)` for each expert. The aggregator computes `p(y|x) = sum_i g_i(x) p_i(y|x)`. Expert IDs are sorted before fitting so that moving or reordering nodes cannot change the gate mapping. Inference records the raw predictions and gate weights separately. All members run. The keyword router is the operation that skips a branch.

The [joint optimizer](../src/network/mixture.rs) minimizes negative log likelihood. For the true class, the posterior responsibility is `r_i = g_i p_i / sum_j g_j p_j`. The implementation uses log probabilities and log-sum-exp. The gate logit gradient is `g_i - r_i`. The expert logit gradient is its softmax cross-entropy gradient multiplied by `r_i`. Tests compare these gradients and selected hidden and output weights to finite differences. The [training guide](training.md) explains the bounds, data pooling and cancellation behavior.

### Local help desk replies

For graphs using the demo labels, **Help desk chat · demo** maps each message to a class and generates a brief tip. A second network trains on first use using 12 built-in English and Russian reply sequences. It predicts one of 36 tokens at a time, conditioned on the class, language, a topic-specific keyword cue, position and the preceding two words. Decoding selects the highest scoring permitted token for the topic and language. It requires an end token within a 16-word bound. The model has 9,412 parameters. The displayed time includes initial training on first use. Later requests reuse the network in memory.

The chat displays recent messages but classifies each one independently. The examples describe generic support actions. There is no order database, personal account access or general-purpose language understanding. Other language models use the optional worker.

### Parameter and memory accounting

The run summary counts the distinct trainable parameters in selected graph nodes. The active count includes the executed experts and any gate used by the graph. Unused experts in the project and any separate baseline prediction are excluded. For the demo the sizes are 8,323, 8,323 and 16,515, or 33,161 in total. Routing can reduce the active count while the models stay in host memory. A dense mixture counts all its classifiers and its neural gate. The reply UI shows the generator parameter count separately.

The Experts view reports the byte size of weights and optimizer arrays. Playground reports the Rust process working set after inference, excluding separate WebView2 and inference processes. The timer covers graph validation, active predictions and combination. It excludes the separate comparison run, serialization and rendering. Training reports completed epochs, measured mean loss and elapsed time. Remaining time extrapolates the mean duration of completed epochs. The optional GPU path uses DirectCompute with a hardware adapter. It compiles the three embedded Shader Model 5 kernels locally. The Rust session owns a device context and two bounded 2,887,700-byte buffers per job. It reuses them across epochs and participating models. Batches larger than 256 rows are split into chunks without changing the optimizer step boundary. Each gradient is reduced in row order. The CPU computes classifier softmax or bounded regression outputs, the stable loss and its output derivatives, then applies the same SGD or Adam update on both paths. The same shaders accept the supported widths and feature dimensions. Hardware adapter discovery and memory admission use DXGI. No CUDA runtime or software GPU emulation is involved.

The [Windows installer](installation.md) uses a separate local identity helper. The desktop, model format and portable archive do not require a certificate.

## Persistence and local execution

A project uses UTF-8 JSON with `format: 1`. Older files without optional variants, learned gate, width, named signal or rounds fields load with their original interpretation. A width omitted from an older model means 32. Version 0.1.0 uses strict deserialization and can reject files containing the new fields. Keep an original copy before editing it with the newer release. Every expert stores its own model, data, configuration and remaining epochs. The graph records node identifiers, model references, positions, operator settings and directed edges. Project reads are size-limited and validated before replacing the current session. A save writes and synchronizes a temporary file in the same directory before replacing the destination. No guarantee is made against media failure.

During training the service works on a candidate project. A stop request is checked between epochs. A saved checkpoint includes the current random generator and optimizer state. User-requested project saves remain separate. The model export excludes training rows and graph data. Session checkpoints, local settings, the browser profile and recent file list stay in the user's local application data.

The [optional worker](local-worker.md) implements a separate text-generation and multiple-choice protocol. Its fixed models, GPU restrictions and memory costs do not apply to the bundled classifiers.
