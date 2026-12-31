# Create an independent expert

The expert wizard accepts text labels, named numeric samples and paired short text responses. For numeric or generator models choose the corresponding model kind and consult the [dataset formats](training.md#dataset-formats). The family, activation and hidden layers are selected when creating the model. The same architecture remains fixed when continuing to train those weights. Follow [a typed HREN flow](hren-flow.md) to connect different tasks and add recurrence.

## Build a text classifier from a CSV

1. Select **Create Project**, enter a name and choose **Add Expert**.
2. Name the expert. **Words + characters** is a useful starting point for short messages.
3. Select **Choose CSV file**. The first row must be `text,label`. Use UTF-8. Each class needs examples. The [included messages](../assets/helpdesk.csv) show the format.
4. Under **Architecture and capacity** on the training profile screen, **Dense MLP**, tanh and **Compact** reproduce the original one-layer, 32-unit architecture. Select **Balanced**, check **Resource estimate**, then choose **Start training**. After training, choose **Test** to try an example. The network predicts one of the labels it learned.
5. Add a second expert using **Characters** and the same labels. In **Builder**, choose **Auto Connect**, then **Test graph**. Enter a message, choose a baseline under **Compare with** and run the test.
6. Save the project. Changing or training one expert leaves the other expert's weights intact.

## Choose the model design

For a new expert, the **Network** selector offers Dense MLP and Residual MLP. A dense model can have 1–32 hidden layers, each 1–32,768 units wide. A residual model requires at least two equal-width hidden layers. The **Activation** selector offers tanh, ReLU and Leaky ReLU. Choose a **Capacity** preset or **Custom layers**, where comma-separated widths such as `512, 256` define the hidden layers.

The parameter limit and machine resources constrain usable combinations. Review the **Resource estimate** for the selected data, architecture and training settings. It includes parameter count, effective training rows, model memory, estimated training RAM and file sizes, compatible GPU details and the estimated device. **Apply suggested** takes the resource-based size suggestion for the currently selected family and activation. You can also choose custom dimensions and check them again. Change the training device between Auto, CPU and GPU when appropriate. See the [architecture, resource estimates and device details](training.md#network-and-training-settings).

When you train an existing expert, the wizard shows **Fixed architecture**. To explore another design, create a new expert and use the same compatible dataset. Saving the project preserves both models for comparison.

## Manage and import experts

The expert menu lets you rename, duplicate, export or remove an expert. Duplication copies weights, optimizer state and the current dataset. Removal also deletes that expert's connections. Repair any unfinished graph before testing it again.

**Import Model** accepts an exported Studio `.expert` file for any supported kind. It stores a versioned JSON network with labels, architecture, optimizer buffers, training counters and random state. Earlier single-layer models retain their version 1 representation. Larger parameter arrays in new models use lossless FP32 base64 encoding inside the JSON. See [saving and limits](training.md#saving-and-continuing-training). Select a compatible CSV to continue training an imported network. To introduce a new label vocabulary, create a new expert. The legacy ensemble templates require the same ordered label set. Typed flows use named inputs and outputs, which may represent different expert tasks.

A `.hren` project also includes training texts, graph positions, links and configuration. It does not depend on the source CSV remaining in place. Keep your own copies of important projects. **Save as** is available from the menu beside Save or with Ctrl+Shift+S.
