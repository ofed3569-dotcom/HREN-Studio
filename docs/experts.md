# Create an independent expert

The expert wizard accepts text labels, named numeric samples and paired short text responses. For numeric or generator models choose the corresponding model kind and consult the [dataset formats](training.md#dataset-formats). The width is selected when creating the model. Follow [a typed HREN flow](hren-flow.md) to connect different tasks and add recurrence.

## Build a text classifier from a CSV

1. Select **Create Project**, enter a name and choose **Add Expert**.
2. Name the expert. **Words + characters** is a useful starting point for short messages.
3. Select **Choose CSV file**. The first row must be `text,label`. Use UTF-8. Each class needs examples. The [included messages](../assets/helpdesk.csv) show the format.
4. Select **Balanced** and **Start training**. After training, choose **Test** to try an example. The network predicts one of the labels it learned, even for an unrelated message.
5. Add a second expert using **Characters** and the same labels. In **Builder**, choose **Auto Connect**, then **Test graph**. Enter a message, choose a baseline under **Compare with** and run the test.
6. Save the project. Changing or training one expert leaves the other expert's weights intact.

The expert menu lets you rename, duplicate, export or remove a classifier. Duplication copies weights, optimizer state and the current dataset. Removal also deletes that expert's connections. Repair any unfinished graph before testing it again.

**Import Model** accepts an exported Studio `.expert` file for any supported kind. It stores a versioned JSON network with labels, optimizer buffers, training counters and random state. Select a compatible CSV to continue training an imported network. To introduce a new label vocabulary, create a new expert. The legacy ensemble templates require the same ordered label set. Typed flows use named inputs and outputs, which may represent different expert tasks.

A `.hren` project also includes training texts, graph positions, links and configuration. It does not depend on the source CSV remaining in place. Keep your own copies of important projects. **Save as** is available from the menu beside Save or with Ctrl+Shift+S.
