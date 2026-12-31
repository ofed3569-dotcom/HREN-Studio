# Training a text classifier

HREN Studio trains a small supervised neural network using labeled text. Each model
predicts one of the classes present in its initial training dataset. It uses
hashed text features, one fully connected hidden layer and a softmax output layer.
Training and prediction run locally. Classifier inference uses the CPU.

## Training device

Choose **Auto**, **CPU** or **GPU** in **Settings → Training device**, or change the same preference on the training profile screen. Studio remembers it on this PC. It applies to the demo, adding, training or resuming an expert and training a dense mixture. Project files contain portable weights, optimizer state and random state. Opening a project does not change the device setting.

| Mode | Selection |
|---|---|
| Auto | Use CPU for fewer than 1,024 rows. For larger sets, try a compatible hardware adapter and use CPU if one cannot be initialized. |
| CPU | Use the Rust reference implementation for every batch. |
| GPU | Use DirectCompute on a hardware Direct3D 11 adapter at feature level 11.0 or above. The default profile and small demos are supported. |

The GPU button is disabled if the hardware probe fails. Studio tries hardware adapters in descending order of dedicated memory. A failed manual GPU request returns an error. If a running job loses its device, Studio discards the candidate and preserves the previous model. Reopen the last independent checkpoint or retry on CPU. When a GPU preference can no longer be restored on startup, the app announces the switch to Auto.

The GPU computes the input projection, hidden activation, output projection and backpropagated parameter gradients. Rust prepares the features, computes the loss and output derivatives, and updates the weights and optimizer state on the CPU. The model uses FP32. Transfers and device initialization can make small jobs slower on GPU. The Auto threshold is a heuristic, not a measured break-even point. Rounding can differ between devices. The optional external language model worker has a separate CUDA setting.

The running job reports the actual device. When supported, VRAM is the process’s local segment usage on that adapter, sampled through DXGI. The compute buffer counter reports the size of the GPU work buffer. The readback buffer has the same size in staging memory. These numbers measure different things and must not be added together. The driver releases the device resources after the job. See the [hardware tests](verification.md#cpu-and-gpu-training).

## Dataset format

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

## Feature types

| Kind | Input size | Features |
|---|---:|---|
| Word | 256 | Counts of lowercase alphanumeric word tokens |
| Char | 256 | Counts of character sequences of length 2–4 within words, including word boundaries |
| Hybrid | 512 | Word and character features in separate, equally weighted channels |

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
the output logits are \(z = W_2h+b_2\). The hidden layer has 32 units. If \(D\)
is the input size and \(C\) the number of labels, the model has
\(32D + 32 + 32C + C\) trainable parameters.

| Kind | Parameters (2 labels) | Parameters (64 labels) |
|---|---:|---:|
| Word / Char | 8,290 | 10,336 |
| Hybrid | 16,482 | 18,528 |

Weights start from a seeded uniform distribution using the Xavier bounds for
each layer. Biases start at zero. Softmax probabilities are computed after
subtracting the largest logit. Training minimizes categorical cross-entropy
with gradients propagated through both layers. The reported epoch loss is
the mean cross-entropy for the training examples at the time each example was
processed. It reflects the training trajectory within that epoch. Evaluate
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
The model's existing feature type and labels determine its architecture
throughout continued training.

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
| Project file size | 64 MiB |
| Text per sample or prediction | 16 KiB |
| Label | 128 UTF-8 bytes |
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

1. Save up to six graphs from **Builder → Variants**. Switch between them or undo a graph change without changing the model weights.
2. Select **Current graph** in Playground. Open **Evaluate a test set**. Choose the [24 demo examples](../assets/helpdesk-test.csv) for the help desk labels, or open a separate UTF-8 CSV with `text,label`.
3. Include all classes, no repeated messages, at most 1,000 examples and at most 4 MiB. Comparisons ignore letter case and normalize whitespace when checking for repeats and overlap with the training rows currently stored for the evaluated experts. This cannot exclude paraphrases, past datasets, or unseen training records from imported models.
4. Read accuracy and macro F1 for the graph and each saved variant with compatible labels. Expand an entry for class precision, recall, F1, support and a confusion matrix. Rows are true classes and columns are predicted classes. Zero denominators give zero. Ties use the first label in sorted order and are counted. The single-message result still shows tied winners together.

Test data is read for that evaluation only. Keep an independent final set if you have used these results to select a configuration.
