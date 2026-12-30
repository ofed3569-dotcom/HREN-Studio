# How Studio executes a graph

The Rust package exposes a portable classifier engine and a Windows desktop binary. The binary starts a Tao window, embeds WebView2 through Wry and serves bundled assets over a private protocol. There is no local HTTP server. The renderer edits topology and sends a graph snapshot to Rust for validation, inference and saving. It receives model summaries and execution traces. It never evaluates weights.

| Location | Responsibility |
|---|---|
| `src/network.rs` | CSV parsing, sparse features, neural forward and backward passes, Adam and SGD |
| `src/graph.rs` | Structural checks, topological order, routing, combination, active parameter counts |
| `src/project.rs` | Versioned documents, validation, size checks and replacement saves |
| `src/studio.rs` | Session, training, checkpoints, recent projects and requests |
| `src/system.rs` | Working set, available RAM and adapter descriptions |
| `src/desktop.rs` | Windows shell, local origin, dialogs and off-thread request dispatch |
| `src/compat.rs` | Optional trusted native inference worker, outside the editable classifier graph |
| `ui/` | English and Russian views, graph editor and in-memory undo history |

## Values and execution

A graph contains at most 96 nodes and 256 edges. Node coordinates have no numerical effect. A project may store a draft with open ports. Before running, Rust checks the graph, model availability and exact class order. There must be a single input, a single output and a path to the output for every node. Incomplete graphs and cycles cannot run. A queue visits nodes in topological order and executes each active node once. A model can appear once in the graph and its output can feed several consumers.

| Node | Behavior |
|---|---|
| Input | Makes the request text available to one or more downstream nodes. |
| Expert | Produces a probability vector from the original text. When preceded by a prediction, it averages its own vector and that prediction with equal weights. |
| Router | Matches a case-insensitive substring in the input text. Port 0 carries a match and port 1 carries all other requests. Only one branch runs. |
| Aggregator | Takes at least two incoming connections. Computes a mean or a vote distribution over the active incoming predictions. Skips inactive branches. |
| Output | Returns the vector on its only incoming edge. |

A prediction is a finite vector in sorted label order. An arithmetic mean assigns equal weight to each active incoming edge. Voting assigns one vote to the most likely class on each edge. If that edge has several top classes, they split the vote. The output divides by the number of active edges. A share of votes is distinct from a calibrated probability. Exact ties at the output are shown together.

### What changes between templates

For three expert predictions *a*, *b* and *c*, parallel averaging yields *(a + b + c) / 3*. A sequential chain computes *(a + b) / 2* and then averages that result with *c*. This gives *a/4 + b/4 + c/2*. The three-expert hierarchical template gives the same weights by grouping the first two experts, then combining that group with the last expert. The traces differ. With more experts the grouping also affects the weights.

The routed template uses the first two eligible experts. Select its router to edit the keyword. Matching is a deterministic string rule. Choosing a classifier downstream of another classifier does not pass its hidden layer. No template merges weights, trains a shared gate, propagates gradients between experts or trains a joint mixture-of-experts model. The project name expands to Hierarchical Recurrent Expert Network. This alpha deliberately restricts the editable graph to acyclic execution.

### Parameter and memory accounting

The run summary counts the distinct trainable parameters in selected graph nodes. The active count includes only executed experts. Unused experts in the project and any separate baseline prediction are excluded. For the demo the sizes are 8,323, 8,323 and 16,515, or 33,161 in total. Routing can reduce the active count while the models stay in host memory.

The Experts view reports the byte size of weights and optimizer arrays. Playground reports the Rust process working set after inference, excluding separate WebView2 and inference processes. The timer covers graph validation, active predictions and combination. It excludes the separate comparison run, serialization and rendering. Training reports completed epochs, measured mean loss and elapsed time. Remaining time extrapolates the mean duration of completed epochs. Classifier training does not allocate CUDA memory.

## Persistence and local execution

A project uses UTF-8 JSON with `format: 1`. Every expert stores its own model, data, configuration and remaining epochs. The graph records node identifiers, model references, positions, operator settings and directed edges. Project reads are size-limited and validated before replacing the current session. A save writes and synchronizes a temporary file in the same directory before replacing the destination. No guarantee is made against media failure.

During training the service works on a candidate project. A stop request is checked between epochs. A saved checkpoint includes the current random generator and optimizer state. User-requested project saves remain separate. The model export excludes training rows and graph data. A checkpoint, local settings, browser profile and recent file list stay in the user's local application data.

The [optional worker](local-worker.md) implements a separate text-generation and multiple-choice protocol. Its fixed models, GPU restrictions and memory costs do not apply to the bundled classifiers.
