# Training independent experts

Studio trains independently configured neural networks on local data, including examples formed automatically from unlabelled sources. An expert owns its dataset, weights, architecture, random state and optimizer. The model family includes text and signal classifiers, bounded numerical regressors and learned short-response generators. Graphs connect the named numerical fields or text that experts produce. Training and prediction run locally. Graph inference and graph-level goal optimization use the CPU.

## Training device

Choose **Auto**, **CPU** or **GPU** in **Settings → Training device**, or change the same preference on the training profile screen. Studio remembers it on this PC. It applies to the demo, adding, training or resuming an expert and training a dense mixture. Project files contain portable weights, optimizer state and random state. Opening a project does not change the device setting.

| Mode | Selection |
|---|---|
| Auto | Use CPU when effective training rows × trainable parameters is below 8,388,608. At or above that threshold, try a compatible hardware adapter when the model fits. Fall back to CPU if required. |
| CPU | Use the Rust reference implementation for every batch. |
| GPU | Use DirectCompute on a hardware Direct3D 11 adapter at feature level 11.0 or above. The selected model and a physical training chunk must fit the available resources. |

The GPU button is disabled if the hardware probe fails. Studio enumerates physical adapters through DXGI. It excludes software and remote adapters, including the Microsoft Basic Render Driver that can appear without the software flag ([DXGI documentation](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/d3d10-graphics-programming-guide-dxgi)). It ranks eligible adapters by available local video-memory budget when reported. Without that measurement, it uses an estimated budget of 75% of dedicated capacity. For adapters with less than 256 MiB dedicated memory, it uses the larger of that allowance and a quarter of reported shared memory. Compatible integrated adapters are eligible. The hardware path requires Direct3D feature level 11.0 and Shader Model 5 compute support and is independent of GPU vendor and CUDA compute capability. A failed manual GPU request returns an error. When Auto loses the device during independent training, the unsuccessful epoch is discarded and retried on CPU from the last completed epoch. For joint training, Auto retries the joint operation from its unchanged starting state. Explicit GPU mode reports the failure and leaves committed models intact. When a GPU preference can no longer be restored on startup, the app announces the switch to Auto.

The GPU computes layer projections, activations, residual additions and backpropagated parameter gradients. Rust prepares the features, computes the loss and output derivatives, and updates the weights and optimizer state on the CPU. The model uses FP32. Transfers and device initialization can make small jobs slower on GPU. The Auto threshold uses a parameter-row work estimate. Actual device performance depends on layer dimensions, batch size and the adapter. Rounding can differ between devices. The optional external language model worker has a separate CUDA setting. Inference for Studio's trainable experts and graph evaluation uses CPU.

The GPU allocates and reuses four structured compute buffers for weights, activations, deltas and parameter gradients. The job also owns a readback staging buffer and a 64-byte constant descriptor. Each buffer is limited to 128 MiB. The physical chunk contains at most 256 rows and is reduced according to available memory, per-resource limits and a parameter-row work ceiling of 536,870,912. This does not change the optimizer update boundary. Each shader dispatch is tiled into groups of 128 threads, with up to 65,535 groups per dispatch and a target of 8,388,608 estimated work units per tile, subject to the minimum size of one thread group. This supports models whose parameter dimensions exceed one dispatch.

The running job reports the actual device. When supported, GPU memory is the process's local segment usage on that adapter, sampled through DXGI. On integrated GPUs this can include shared system memory. **Compute buffers** reports the total allocated buffer bytes, including staging and the descriptor. Allocation can change with the model and chunk size. The two measurements have different meanings. The driver releases the device resources after the job. See the [hardware tests](verification.md#cpu-and-gpu-training).

## Dataset formats

### Text classifiers

Import a UTF-8 CSV file with the header `text,label`. Each subsequent row contains
one text and its class label. An example file follows.

```csv
text,label
"The train arrives at six.",transport
"Поезд прибывает утром.",transport
"An apple, please.",food
"Красное яблоко",food
```

Fields containing commas, line breaks or double quotes must be enclosed in
double quotes. Escape a double quote inside a quoted field using two consecutive
double quotes. The parser accepts CRLF and LF line endings and an optional UTF-8
byte order mark. Labels are case-sensitive and displayed in sorted order. Empty
or whitespace-only text and labels are invalid. Labels may contain spaces and
punctuation, with control characters excluded.

For a new classifier, provide at least two distinct labels. When continuing
training with new data, use the labels already defined by the model. Include
representative examples of each class and reserve separate labeled examples for
evaluation.

### Named numerical experts

Choose **Signal regression** and use one or more `in:FIELD` and `out:FIELD` columns. Values are finite numbers in [-1, 1]. Normalize quantities from the original application before training and inference, and use the same scale consistently.

```csv
in:load,in:ambient,out:heat
0.0,0.0,0.0
0.5,0.3,0.342
-0.5,0.1,-0.218
```

Choose **Signal classifier** for numerical inputs with a categorical target. The input columns are followed by `label`. They are normalized in the same way.

```csv
in:heat,in:budget,label
-0.4,0.5,normal
0.7,-0.4,priority
```

Signal field and signal-classifier class names are case-sensitive and sorted to form the input and output contracts. They may contain up to 64 UTF-8 bytes and must be unique within the input or output namespace. A name can be both an input and an output (for example the previous and next value of a state). The name `text` is reserved for the text channel. Up to 192 numerical inputs and 192 numerical outputs are supported. Continue training with the same input fields and compatible targets.

### Learned short text responses

Choose **Text generator** and supply UTF-8 pairs.

```csv
text,response
delivery,check tracking
billing,review invoice
returns,request return
```

The expert builds a vocabulary from the response words plus a reserved end token. For training, a pair with \(n\) response words provides \(n+1\) next-token examples, including the end token. New models read ordered prompt features, up to 16 previous output words and the output position. Legacy models retain their three-word context and original encoding. Greedy decoding stops at the end token or the configured generation cap. In Builder, **Reply tokens** sets the cap for each reply expert in the graph from 1 to 64 (default 64). The maximum vocabulary is 256 tokens including the end token. Continuing training requires words present in the existing vocabulary. Words are split on whitespace. The small model can learn mappings on suitable examples and can emit incorrect, incomplete or empty responses on new prompts.

All four dataset formats support CSV quoting. To build a typed network from these models, see [hierarchical and recurrent flows](hren-flow.md).

## Self-supervised sources and feedback

Select a compatible expert type in the Add Expert wizard. The data step offers the following sources.

| Source | Expert | Automatically derived learning target |
|---|---|---|
| UTF-8 text file | Text generator | The continuation of a disjoint window of words, given its prefix |
| Public HTTP(S) page or caption URL | Text generator | Continuations extracted from readable page text or an accessible subtitle track |
| Local VTT or SRT subtitles | Text generator | Continuations from caption text, with timing and markup removed |
| Unlabelled numerical CSV | Signal regression | The next observation, given the previous observation |
| PNG, JPEG or BMP image folder | Signal regression | The centre RGB pixel, given eight surrounding RGB pixels |
| Folder of ordered video frames | Signal regression | The centre RGB pixel in the following frame, given a previous 3×3 RGB patch |
| Local MP4, MOV or AVI | Signal regression | The centre RGB pixel in a later decoded video frame, given the earlier RGB patch |
| Images in class-named subfolders | Signal classifier | Class label from its folder, given 4×4 spatial RGB means |
| [DeiT Tiny](vision.md) class folders | Signal classifier | Class label from its folder, given the normalized CLS of one image |
| DeiT Tiny image folder | Signal regression | Clean CLS, given the CLS of the masked image |
| DeiT Tiny frame folder or local video | Signal regression | Next sampled frame CLS, given the current frame CLS |

The text source uses windows of at most 24 words. A new corpus expert chooses its vocabulary from the training portion and maps rare or unseen target words to an explicit `<unk>` token when necessary. The estimate reports mapped targets. This is word-level continuation learning for a small domain vocabulary. It is not a general language model.

The web reader fetches only a user-selected public text URL and, if present, an explicit caption track. It has a 2 MiB response limit, bounded redirects and timeouts, and accepts readable HTML, plain text, VTT and SRT. Video without accessible captions can be supplied as a local transcript, a local supported video file or a folder of extracted frames. Only use sources you have permission to process. The RGB modes work without model files. The [optional visual encoder](vision.md) has its own verified model download. It processes frames locally and skips audio.

For numerical sequence learning, use plain column names and chronological rows in the normalised range from −1 to 1, for example:

```csv
temperature,load
-0.2,0.1
-0.1,0.15
0.0,0.2
0.1,0.25
```

For frame learning use ordered file names such as `0001.png`, `0002.png`. A local video can also be decoded with Windows Media Foundation, subject to the installed codec, a 512 MiB input allowance and bounded duration, frame count and resolution. It samples approximately one frame per second from the first 120 seconds. The program selects disjoint pairs, extracts deterministic patches and keeps the examples from a physical image or frame pair in the same validation group. The Windows image decoder checks image dimensions, file sizes and dataset bounds. The single-expert Playground can load an image to construct the matching numerical input.

After testing an individual expert, use **Teach from feedback** to supply a confirmed expected class, response or numerical target. Studio adds or replaces that input in the attached training data, retains other examples and continues the expert with a short training plan. A correction that was part of the current validation set is removed from that set. The architecture, named fields and vocabulary of an existing model remain fixed.

## Validation and independent testing

Choose a validation percentage and a seed on the training profile. Studio groups feature-equivalent inputs, excludes known previously observed inputs from a new validation set, and retains at least one training example for every classifier class. Ordered numerical sequences reserve their trailing observations with an excluded boundary pair. Images and frame pairs keep their entire source group together. Very small or unsuitable datasets may yield fewer validation examples than requested, which the estimate reports. No validation row is used in gradient training.

At the end of each committed epoch Studio measures fixed-weight training and validation objectives on deterministic subsets of up to 256 effective rows and a bounded parameter-row budget. The displayed row count is the actual measured sample count, including expanded reply tokens. The running minibatch loss is a different measurement. Classification reports accuracy and cross-entropy, numerical regression reports MSE, MAE and RMSE, and reply learning reports teacher-forced next-token accuracy. Expert history stores up to 512 measured epochs.

Use **Evaluate a test set** in Playground for a separate graph or an individual expert. Test examples are never added to training. Project files retain bounded fingerprints of the inputs used for both training and validation, even after replacing the dataset or joint training. Imported and older models may have incomplete history. The evaluation reports that uncertainty and known overlaps. For a graph, a new full root input can still contain previously observed numerical projections for individual experts, which is reported separately. Use an untouched final test set for model comparisons.

## Feature types

| Kind | Input size | Features |
|---|---:|---|
| Word | 2,048 | Ordered word and punctuation unigrams, bigrams and trigrams |
| Char | 2,048 | Character sequences of length 2–5, including interword boundaries |
| Hybrid | 4,096 | Word and character features in separate, equally weighted channels |
| Signal / Signal classifier | 1–64 | Named normalized values |
| Text generator | 4,096 | Ordered prompt features and position-aware recent token context |

New text experts use a versioned signed hashing scheme with 2,048 bins per channel. Unicode lowercase conversion and local word and character sequences preserve information about order, punctuation and boundaries. Hash collisions remain possible, so equivalent conflicting labelled inputs are rejected before training. Each nonzero channel is normalized by its Euclidean norm, with hybrid channels scaled by 1/√2. Models saved in the older format retain their 256-bin channels and original features and can continue their original checkpoints.

Word features are a starting point for datasets where individual tokens carry
class information. Character features can help when spelling or word endings vary.
Hybrid combines both at the cost of more parameters.

## Network and training settings

Select **Architecture and capacity** when creating an expert. The **Network** selector offers **Dense MLP** and **Residual MLP**. Choose **Activation** (tanh, ReLU or Leaky ReLU) and a **Capacity** preset or **Custom layers**. Enter comma-separated widths for custom layers, such as `512, 256`. The model accepts 1–32 hidden layers, each with a width from 1 to 32,768, subject to the total limit of 33,554,432 (32 Mi) trainable parameters. A residual MLP requires at least two hidden layers of identical width.

Let \(n_0=D\) be the number of input features, \(n_1,\ldots,n_L\) the hidden widths, and \(n_{L+1}=C\) the output size. The dense hidden layer computes \(h_i=f(W_i h_{i-1}+b_i)\) with \(h_0=x\). In the residual family, the first layer has the same operation and later hidden layers compute \(h_i=h_{i-1}+f(W_i h_{i-1}+b_i)\). The identity connections have no trainable parameters. Both families compute output logits \(z=W_{L+1}h_L+b_{L+1}\). The parameter count includes all weights and biases,

\[
P=\sum_{i=1}^{L+1} n_i(n_{i-1}+1).
\]

The following table gives the original single-hidden-layer dense models with tanh and width 32.

| Kind | Parameters (2 labels) | Parameters (64 labels) |
|---|---:|---:|
| Word / Char | 65,634 | 67,680 |
| Hybrid | 131,170 | 133,216 |

For tanh, the activation is \(\tanh(z)\). ReLU computes \(\max(0,z)\), and Leaky ReLU returns \(z\) for positive inputs and \(0.01z\) otherwise. At zero, the implemented derivative is zero for ReLU and 0.01 for Leaky ReLU. Weights start from a seeded uniform distribution using Xavier bounds for tanh and for the output layer, and fan-in scaled bounds for ReLU and Leaky ReLU hidden layers. Residual hidden transformations use an additional scale of \(1/\sqrt{L-1}\). Biases start at zero.

Softmax probabilities are computed after subtracting the largest logit. Classification and next-token training minimize categorical cross-entropy. Signal regression uses a bounded output \(\hat y=\tanh(z)\) and minimizes mean squared error across its output fields. Its derivative with respect to output logit \(z_j\) is \(2(\hat y_j-y_j)(1-\hat y_j^2)/C\). Backpropagation covers all layers and includes both the identity and transformed branches in residual networks. The reported loss is the mean objective value for the examples at the time each was processed. During an independent training epoch the interface shows the processed rows and running mean loss. Evaluate predictions on held-out examples to estimate generalization performance.

### Estimate resources before training

The training profile screen shows **Resource estimate** for the selected dataset, architecture and training settings. It reports the input and output dimensions, effective training rows (including expanded reply tokens), parameters, model memory, estimated training RAM and available RAM, model and project storage estimates and estimated device. The GPU section displays the selected compatible adapter, required versus free memory and the estimated physical rows per batch. **Fits** indicates that the available resource and file-size checks passed. **Start training** is enabled after a successful estimate. **Recalculate** refreshes the estimate.

The model memory count is \(12P\) bytes for the three FP32 arrays (parameters and Adam's two moment arrays). Training RAM is a larger conservative estimate that accounts for copies of the project and transactional epoch, gradients, activations, datasets, serialization and GPU staging, with additional reserve. The displayed work per epoch is \(P\) times effective training rows. These estimates are made before allocating the model and do not measure prediction quality or training duration.

For a new expert, **Apply suggested** uses the resource-based size suggestion when one is available. Studio checks candidate widths from larger to smaller within the selected Dense or Residual family and retains the selected activation. It recommends the largest fitting candidate within a CPU work target of 30 million parameter-rows, or a GPU target of 200 million parameter-rows multiplied by the adapter budget in whole GiB (clamped to 1–16). If none of the fitting candidates meet the work target, it offers the smallest fitting candidate. The suggestion is a hardware and work-sizing heuristic. Custom supported architectures can be larger or smaller, and their estimates are checked again before training.

| Setting | Meaning |
|---|---|
| Epochs | Passes through the dataset |
| Batch | Number of shuffled samples per minibatch |
| Learning rate | Step size for the optimizer |
| Optimizer | Adam or plain minibatch stochastic gradient descent (SGD) |
| Accumulation | Minibatches to combine before a parameter update |
| Checkpoint | Epoch interval for saving training progress. Use 0 to disable periodic saves. |

Mini-batch gradients are summed until the accumulation interval is reached, then
divided by the actual number of samples in the update. The final partial group
of each epoch is included. Each Adam update uses bias-corrected first and second
moments with \(\beta_1 = 0.9\), \(\beta_2 = 0.999\) and \(\epsilon = 10^{-8}\).

Fast, Balanced and Quality use Adam with a batch size of 16, a requested learning rate of 0.01 and one minibatch per update. They target 32, 128 and 384 optimizer steps with parameter-row work budgets of 64 million, 512 million and 2 billion respectively. The effective epoch count is computed from the actual training rows and architecture, bounded between 1 and 1,000. Custom exposes the requested settings. All new models and explicitly started new training plans use a stable policy. Adam's effective rate is capped at \(0.01\min(1,128/W)/\sqrt{L}\), where \(W\) is the largest hidden width and \(L\) the number of hidden layers. The mean gradient norm is clipped at 5 on both devices, and the stable regression derivative uses the logit to avoid premature rounding to zero. The estimate displays the actual rate and number of updates. A wider network can require a smaller step. The best setting remains specific to the data and task.

| Optimizer | Epochs | Batch | Learning rate | Accumulation |
|---|---:|---:|---:|---:|
| Adam | 20 | 16–32 | 0.01 | 1 |
| SGD | 50 | 16–32 | 0.1 | 1 |

Adjust the learning rate, number of epochs and feature type based on
held-out predictions and loss. Reported probabilities are softmax scores
and may require calibration before they can be interpreted as reliable
probabilities of correctness.

## Saving and continuing training

The model stores all weights and biases, sorted labels, feature kind, architecture, completed
epoch count, last epoch loss, Adam moments and update count, and pseudorandom
generator state. **Stop and save checkpoint** can interrupt an independent epoch. The partial epoch is discarded and the checkpoint preserves the last completed epoch, including its optimizer and random state. Each editing session writes its own checkpoint of the whole project. A periodic save or a stop replaces the snapshot for that session. Opening a project, even with the same name, starts a new session. Home → Checkpoints lists the name, time and size. Open a snapshot to recover an unsaved copy and choose Resume next to a paused expert. Save the copy to keep a permanent project. Delete individual snapshots from Home when no longer needed. There is no automatic expiration. A single legacy checkpoint can still be opened.

Continuing a saved model with the same executable, machine, floating-point
environment, dataset order and training settings preserves the training
sequence. SGD has no momentum state. If an optimizer is changed to SGD and then
back to Adam, Adam continues from the previously saved moments and update count.
The model's stored kind, layer dimensions, activation, family, input fields and labels or vocabulary determine its architecture throughout continued training. The wizard shows **Fixed architecture** when training an existing expert. To choose another architecture, create a new expert. This leaves the existing weights unchanged.

Old version 1 and 2 model files retain their original encoding, weights and checkpoint behaviour. New experts use model format 3, with explicit architecture, feature encoding and stable update policy. Explicitly starting a new training plan can enable the stable policy for an older expert while preserving its feature encoding and dimensions. Parameter and optimizer arrays with up to 197,120 elements are JSON number arrays. Larger arrays are lossless little-endian FP32 bytes encoded in a base64 string prefixed with `f32le:`. The conservative storage estimate allows 64 bytes per parameter for the three JSON arrays or 16 bytes per packed parameter, plus metadata. Keep a separate original copy if you need to open a project with an older release.

## Limits

| Item | Supported range or maximum |
|---|---:|
| Samples | 20,000 |
| Combined text and label bytes | 16 MiB |
| CSV size | 36 MiB |
| Combined training rows in a project after JSON escaping | 20 MiB |
| Project file size | 2 GiB, subject to conservative storage and memory admission |
| Expert model file | 640 MiB |
| Hidden layers and width | 1–32 layers, 1–32,768 units per layer, equal widths and at least two layers for residual |
| Trainable parameters per model | 33,554,432 (32 Mi) |
| Numerical fields | 192 inputs and 192 outputs |
| Generator vocabulary | 256 tokens including EOS |
| Words in a response | 1–64 in training, 1–64 generation cap (default 64) |
| Expanded next-token samples | 20,000 |
| Graph experts | Up to 24 |
| Flow | 96 nodes, 256 edges, 1–16 rounds (memory requires at least two) |
| Flow execution and evaluation work | 4 billion estimated parameter passes per flow request and 4 billion cumulative across the selected evaluation graphs and rows |
| Text per sample or prediction | 16 KiB |
| Text-classifier label or reply token | 128 UTF-8 bytes |
| Signal field or signal-classifier label | 64 UTF-8 bytes |
| Distinct labels | 2–64 for a classifier |
| Epochs per training request | 1–1,000 |
| Total epochs per model | 100,000 |
| Batch size | 1–1,024 |
| Accumulation | 1–1,024 |
| Learning rate | Greater than 0 and at most 1 |
| Checkpoint interval | 0–1,000 epochs |

The model validates its array dimensions, labels, optimizer state and numeric
parameter values before inference or training. An epoch that produces invalid
numeric values or exceeds the supported parameter magnitude is rejected without
replacing the last valid model state.

## Joint training of a parallel graph

Start from **Try Demo**. In Builder select **Variants** and save the mean ensemble. If you also want to preserve the original weights, use **Save as** to make a separate project. Variants store topology and operator settings. They share the current model weights.

Select the aggregator and choose **Train mixture**. Confirm that the experts may change. The graph must connect Input to 2–8 trained classifiers, each directly to the same aggregator, then to Output. Finish any paused training first. All participants must use identical ordered labels. Their hidden architectures may differ.

Studio pools the attached examples of these experts. It counts an identical text once and rejects conflicting labels. All classes must be represented. This mode accepts up to 2,000 examples and 4 MiB of text and labels, subject to a work limit of 2 billion estimated scalar operations on both devices. It initializes a new neural gate for each joint run and updates the gate and the selected classifiers for eight epochs with Adam, a batch size of 16 and a rate of 0.01. Independent training settings stay unchanged. Each expert retains its own original dataset for future independent training.

The operation runs on a private candidate. Canceling a joint run discards its changes. Independent training keeps its separate stop-and-resume behavior, saving only completed epochs. A project stores one learned gate. A different group requires removal of saved variants that still depend on the old gate. The application rejects a mismatched gate. A later independent update may change the mixture's behavior even if the gate is unchanged.

## Optimize a composed system against a goal

Finish any paused expert training and select a valid, trained graph. Choose **Train graph goal** in Builder or Playground and select an example CSV with the graph's desired outputs. The data is used for optimization, so it must be separate from the final test set. Set the iteration budget, step and seed. Studio tests two deterministic parameter perturbations of one participating expert at a time, evaluates the actual graph on the supplied examples, and accepts a change only when its objective improves. The objective is MSE for numerical signals, negative log likelihood for classes, or normalized token edit distance for a generated response. The reported reward is the negative loss. The CPU work estimate and a maximum of 128 iterations bound the search. Stop retains accepted changes and discards an unfinished trial. Adam moments of a changed expert are reset. The graph optimizer does not use a simulator, define an action-space policy or implement general reinforcement learning.

## Measure a graph on new data

See [flow evaluation](hren-flow.md#compare-systems-fairly) for numerical signal and text graphs. For the original classifier ensemble, use these steps.

1. Save up to six graphs from **Builder → Variants**. Switch between them or undo a graph change without changing the model weights.
2. Select **Current graph** in Playground. Open **Evaluate a test set**. Choose the [24 demo examples](../assets/helpdesk-test.csv) for the help desk labels, or open a separate UTF-8 CSV with `text,label`.
3. Include all classes, no repeated feature-equivalent messages, at most 1,000 examples and at most 4 MiB. Evaluation checks recorded training and validation input fingerprints; older or imported models can have incomplete exposure history. It cannot certify semantic independence of paraphrases or unrecorded data.
4. Read accuracy and macro F1 for the graph and each saved variant with compatible labels. Expand an entry for class precision, recall, F1, support and a confusion matrix. Rows are true classes and columns are predicted classes. Zero denominators give zero. Ties use the first label in sorted order and are counted. The single-message result still shows tied winners together.

Test data is read for that evaluation only. Keep an independent final set if you have used these results to select a configuration.
