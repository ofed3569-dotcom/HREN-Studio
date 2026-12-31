# Demonstrations

The main experiments in v0.2.0 are the [four-expert recurrent network and learned text chain](hren-flow.md). They can be trained directly from Home.

[Watch the 32-second HREN demo](media/hren-demo.mp4). The silent montage holds ten application content frames captured by the running 0.2.0 preview. It shows the expert list, memory, numerical inputs and outputs, a comparison of rounds, the learned text chain and the training profile. The frame durations are editorial pauses and do not measure latency.

The original classifier ensemble workflow also remains available.

## A 29-second classifier walkthrough

[Watch the local demo](media/demo.mp4) or [browse screenshots](screenshots.md). The silent clip uses 17 frames captured from the running Windows application. The frames are held for readability. The clip does not measure response times.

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
