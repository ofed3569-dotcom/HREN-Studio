# Demonstrations

The [four-expert recurrent network and learned text chain](hren-flow.md) introduced in v0.2.0 remain available in v0.5.0. Both can be trained directly from Home.

[Watch the HREN demo](media/hren-demo.mp4). For an interactive experiment, train the numerical demo, inspect its memory and six-round trace, change an input, restore the example, and compare two saved topologies. The text-chain demo illustrates how independently trained experts pass generated text through a directed graph. The 32-second silent walkthrough is a montage of eleven real application content frames from the v0.3.0 preview. It shows the architecture selector, resource estimate for 512 → 256 hidden units, independent experts, numerical and text graphs, evaluation and both languages. Frame durations are editorial pauses and do not measure latency.

## Choose the model capacity

To train a new expert, select its type and training data, then open the training profile. Choose a dense or residual MLP, a capacity preset or custom hidden-layer widths, and an activation function. The resource estimate reports the parameter count, training RAM, model and project file estimates, GPU memory budget and the anticipated training device. Apply a fitting suggested architecture if offered, or enter another valid configuration.

Choose Auto, CPU or GPU and start training when the estimate fits. Existing experts retain their architecture for subsequent training. In the Builder, adjust the reply token limit for a graph containing a text generator, from 1 to 64 per reply expert.

[Training profile screenshot](media/signal-profile.png) · [Training guide](training.md) · [Version-specific measurements](verification.md)

The original classifier ensemble workflow also remains available.

## A 29-second classifier walkthrough

[Watch the local classifier walkthrough](media/demo.mp4) or [browse screenshots](screenshots.md). The silent classifier clip uses application frames held for readability. The original walkthrough timings in the table below describe the montage rather than response times.

| Time | Picture and action | Suggested narration |
|---|---|---|
| 0–4 s | Select Try Demo. Show the three connected experts. | “These classifiers read the same support message using different text features.” |
| 4–12 s | Open Experts. Continue training Spelling on its current data with Balanced. | “Train one expert again. Only its epoch count changes.” |
| 12–16 s | Open Builder, select Auto Connect and inspect the aggregator. | “The aggregator averages the three predictions.” |
| 16–20 s | In Playground, enter “Please send my invoice” and compare with Keywords. | “Now compare the ensemble with one expert.” |
| 20–25 s | Show the predicted class, individual scores and timing. | “The message goes to Billing. Here is how each expert scored it.” |
| 25–29 s | Return to Builder and save. | “Highlighted nodes show the last run. Save the project to repeat it.” |

## Compare the same experts two ways

Start with the unmodified demo. Open **Builder → Variants** and save the graph as `Mean`. Select the aggregator and click **Train mixture**. This changes the experts and trains a gate. In Playground, open **Evaluate a test set** and choose the 24 demo examples. Compare the current mixture and `Mean`. Both use the updated experts. To keep the original weights for another trial, save a separate project before joint training.

For a short reply, choose **Help desk chat · demo** and send `Please send my invoice`. Switch to Russian in Settings and try another question. Each reply is based on the new message alone.

For a different experiment, choose the routed template. Set the keyword to `invoice`, then test a message with and without that word. Compare the active parameter counts with the parallel graph. The route chooses a branch by a text rule. The expert on that branch still determines the class.
