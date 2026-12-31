# Training independent experts

Studio trains small supervised neural networks. The model family includes text and signal classifiers, bounded numerical regressors and learned short-response generators. Each expert owns its dataset, weights, architecture, random state and optimizer. Graphs connect the named numerical fields or text that experts produce. Training and prediction run locally. Graph inference uses the CPU.

## Training device

Choose **Auto**, **CPU** or **GPU** in **Settings → Training device**, or change the same preference on the training profile screen. Studio remembers it on this PC. It applies to the demo, adding, training or resuming an expert and training a dense mixture. Project files contain portable weights, optimizer state and random state. Opening a project does not change the device setting.

| Mode | Selection |
|---|---|
| Auto | Estimate training work from effective examples per epoch times trainable parameters. For fewer than 8,388,608 estimated operations, use CPU. Otherwise try a compatible hardware adapter; use CPU if initialization fails. |
| CPU | Use the Rust reference implementation for every batch. |
| GPU | Use DirectCompute on a hardware Direct3D 11 adapter at feature level 11.0 or above. The default profile and small demos are supported. |

The GPU button is disabled if the hardware probe fails. Studio enumerates physical adapters through DXGI. It ranks them by available local video-memory budget when reported, with dedicated capacity as a fallback. Integrated adapters with shared memory are eligible. The hardware path requires Direct3D feature level 11.0 and Shader Model 5 compute support. It is independent of GPU vendor and CUDA compute capability. A failed manual GPU request returns an error. If a running job loses its device, Studio discards the candidate and preserves the previous model. Reopen the last independent checkpoint or retry on CPU. When a GPU preference can no longer be restored on startup, the app announces the switch to Auto.

The GPU computes the input projection, hidden activation, output projection and backpropagated parameter gradients. Rust prepares the features, computes the loss and output derivatives, and updates the weights and optimizer state on the CPU. The model uses FP32. Transfers and device initialization can make small jobs slower on GPU. The Auto threshold is a heuristic. Actual device performance depends on model capacity, batch size and the adapter. Rounding can differ between devices. The optional external language model worker has a separate CUDA setting.

The running job reports the actual device. When supported, the GPU memory measurement is the process’s local segment usage on that adapter, sampled through DXGI. On integrated GPUs this can include shared system memory. The work buffer is 2,887,700 bytes, and a staging buffer of the same size is allocated per training job. The compute buffer counter reports the size of the GPU work buffer. The readback buffer has the same size in staging memory. These numbers measure different things and must not be added together. The driver releases the device resources after the job. See the [hardware tests](verification.md#cpu-and-gpu-training).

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

Signal field and signal-classifier class names are case-sensitive and sorted to form the input and output contracts. They may contain up to 64 UTF-8 bytes and must be unique within the input or output namespace. A name can be both an input and an output (for example the previous and next value of a state). The name `text` is reserved for the text channel. Up to 64 numerical inputs and 64 numerical outputs are supported. Continue training with the same input fields and compatible targets.

### Learned short text responses

Choose **Text generator** and supply UTF-8 pairs.

```csv
text,response
delivery,check tracking
billing,review invoice
returns,request return
```

The expert builds a vocabulary from the response words plus a reserved end token. For training, a pair with \(n\) response words provides \(n+1\) next-token examples, including the end token. The model reads hashed prompt words, the previous three output words and the output position. Greedy decoding stops at the end token or the 64-token cap. The maximum vocabulary is 256 tokens including the end token. Continuing training requires words present in the existing vocabulary. Words are split on whitespace. The small model can learn mappings on suitable examples and can emit incorrect, incomplete or empty responses on new prompts.

All four dataset formats support CSV quoting. To build a typed network from these models, see [hierarchical and recurrent flows](hren-flow.md).

## Feature types

| Kind | Input size | Features |
|---|---:|---|
| Word | 256 | Counts of lowercase alphanumeric word tokens |
| Char | 256 | Counts of character sequences of length 2–4 within words, including word boundaries |
| Hybrid | 512 | Word and character features in separate, equally weighted channels |
| Signal / Signal classifier | 1–64 | Named normalized values |
| Text generator | 512 | Prompt words and hashed autoregressive context |

Tokenization uses Unicode alphanumeric characters and Unicode lowercase
conversion. Character sequences therefore work with Cyrillic and Latin text.
Feature indices are obtained using a deterministic hash of Unicode scalar
values. Each channel's count vector is normalized to unit Euclidean norm when
nonzero, and the two hybrid channels are scaled by 1/√2.
The representation is compact, but different words or character sequences can
map to the same index. Word features discard word order, while character
features preserve only short sequences within a word. Inputs without
alphanumeric characters produce a zero vector.

Word features are a starting point for datasets where individual tokens carry
class information. Character features can help when spelling or word endings vary.
Hybrid combines both at the cost of more parameters.

## Network and training settings

With input vector \(x\), the hidden layer computes \(h = \tanh(W_1x+b_1)\) and
the output logits are \(z = W_2h+b_2\). At creation, choose hidden width \(H=32,64,128\) or \(256\). If \(D\) is the input size and \(C\) the output size, the total trainable parameter count is \(HD+H+HC+C\). The following table uses width 32.

| Kind | Parameters (2 labels) | Parameters (64 labels) |
|---|---:|---:|
| Word / Char | 8,290 | 10,336 |
| Hybrid | 16,482 | 18,528 |

Weights start from a seeded uniform distribution using the Xavier bounds for
each layer. Biases start at zero. Softmax probabilities are computed after
subtracting the largest logit. Classification and next-token training minimize categorical cross-entropy. Signal regression uses a bounded output \(\hat y=\tanh(z)\) and minimizes mean squared error across its output fields. Its derivative with respect to output logit \(z_j\) is \(2(\hat y_j-y_j)(1-\hat y_j^2)/C\). Both losses backpropagate through both layers. The reported epoch loss is the mean objective value for the examples at the time each was processed. It reflects the training trajectory within that epoch. Evaluate
predictions on held-out examples to estimate generalization performance.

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

Fast, Balanced and Quality use Adam with a batch size of 16, learning rate 0.01 and one minibatch per update. They run for 5, 12 and 32 epochs respectively. Quality increases the training budget. It does not guarantee better predictions. Custom exposes all supported settings. The following table suggests additional settings to try.

| Optimizer | Epochs | Batch | Learning rate | Accumulation |
|---|---:|---:|---:|---:|
| Adam | 20 | 16–32 | 0.01 | 1 |
| SGD | 50 | 16–32 | 0.1 | 1 |

Adjust the learning rate, number of epochs and feature type based on
held-out predictions and loss. Reported probabilities are softmax scores
and may require calibration before they can be interpreted as reliable
probabilities of correctness.

## Saving and continuing training

The model stores all weights and biases, sorted labels, feature kind, completed
epoch count, last epoch loss, Adam moments and update count, and pseudorandom
generator state. Stopping waits for an epoch boundary. Each editing session writes its own checkpoint of the whole project. A periodic save or a stop replaces the snapshot for that session. Opening a project, even with the same name, starts a new session. Home → Checkpoints lists the name, time and size. Open a snapshot to recover an unsaved copy and choose Resume next to a paused expert. Save the copy to keep a permanent project. Delete individual snapshots from Home when no longer needed. There is no automatic expiration. A single legacy checkpoint can still be opened.

Continuing a saved model with the same executable, machine, floating-point
environment, dataset order and training settings preserves the training
sequence. SGD has no momentum state. If an optimizer is changed to SGD and then
back to Adam, Adam continues from the previously saved moments and update count.
The model's stored kind, hidden width, input fields and labels or vocabulary determine its architecture throughout continued training. New models can be configured at different widths without changing the existing experts.

The parameter-memory estimate counts the three stored 32-bit floating-point
arrays for weights and biases, first moments, and second moments. JSON file size and
working memory during training vary.

## Limits

| Item | Supported range or maximum |
|---|---:|
| Samples | 20,000 |
| Combined text and label bytes | 16 MiB |
| CSV size | 36 MiB |
| Combined training rows in a project after JSON escaping | 20 MiB |
| Project file size | 256 MiB, subject to conservative storage and memory admission |
| Expert model file | 32 MiB |
| Hidden width | 32, 64, 128, 256 |
| Numerical fields | 64 inputs and 64 outputs |
| Generator vocabulary | 256 tokens including EOS |
| Words in a response | 1–64 in training, up to 64 in generation |
| Expanded next-token samples | 20,000 |
| Graph experts | Up to 24 |
| Flow | 96 nodes, 256 edges, 1–16 rounds; memory requires at least two |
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

Select the aggregator and choose **Train mixture**. Confirm that the experts may change. The graph must connect Input to 2–8 trained classifiers, each directly to the same aggregator, then to Output. Finish any paused training first. All participants must use identical ordered labels.

Studio pools the attached examples of these experts. It counts an identical text once and rejects conflicting labels. All classes must be represented. This mode accepts up to 2,000 examples and 4 MiB of text and labels, subject to the same work limit on both devices. It initializes a new neural gate for each joint run and updates the gate and the selected classifiers for eight epochs with Adam, a batch size of 16 and a rate of 0.01. Independent training settings stay unchanged. Each expert retains its own original dataset for future independent training.

The operation runs on a private candidate. Canceling a joint run discards its changes. Independent training keeps its separate stop-and-resume behavior. A project stores one learned gate. A different group requires removal of saved variants that still depend on the old gate. The application rejects a mismatched gate. A later independent update may change the mixture's behavior even if the gate is unchanged.

## Measure a graph on new data

See [flow evaluation](hren-flow.md#compare-systems-fairly) for numerical signal and text graphs. For the original classifier ensemble, use these steps.

1. Save up to six graphs from **Builder → Variants**. Switch between them or undo a graph change without changing the model weights.
2. Select **Current graph** in Playground. Open **Evaluate a test set**. Choose the [24 demo examples](../assets/helpdesk-test.csv) for the help desk labels, or open a separate UTF-8 CSV with `text,label`.
3. Include all classes, no repeated messages, at most 1,000 examples and at most 4 MiB. Comparisons ignore letter case and normalize whitespace when checking for repeats and overlap with the training rows currently stored for the evaluated experts. This cannot exclude paraphrases, past datasets, or unseen training records from imported models.
4. Read accuracy and macro F1 for the graph and each saved variant with compatible labels. Expand an entry for class precision, recall, F1, support and a confusion matrix. Rows are true classes and columns are predicted classes. Zero denominators give zero. Ties use the first label in sorted order and are counted. The single-message result still shows tied winners together.

Test data is read for that evaluation only. Keep an independent final set if you have used these results to select a configuration.
