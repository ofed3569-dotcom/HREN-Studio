
# Build a hierarchical recurrent network

Each expert in a HREN flow has its own weights, training rows and optimizer. A graph can combine independently fitted experts that perform different tasks. The edges carry named scalar values or text.

## Thermal control demo

Select **HREN network demo** on Home. Four independent numerical experts train on the files below. The inputs and targets are normalized, synthetic quantities for demonstration. They do not represent a calibrated physical system.

| Expert | Inputs | Outputs | Rows |
|---|---|---|---:|
| [Heat](../assets/hren/heat.csv) | `load`, `ambient` | `heat` | 49 |
| [Budget](../assets/hren/budget.csv) | `price`, `reserve` | `budget` | 49 |
| [Cooling](../assets/hren/controller.csv) | `heat`, `budget`, previous `cooling` | `cooling` | 343 |
| [Assessment](../assets/hren/assessment.csv) | `heat`, `budget`, `cooling` | `risk`, `margin` | 343 |

Choose **Test graph → Run test**. The sample input appears as editable numerical fields. Expand **Advanced input · JSON** to see the same values represented as a JSON object.

```json
{"load":0.72,"ambient":0.38,"price":0.25,"reserve":0.8}
```

The heat and budget outputs go to Cooling and Assessment through separate edges. Memory supplies the previous cooling output to Cooling; its value starts at zero. At each round Assessment receives the current predictions from all three experts. The final output carries its risk and margin values. Expand the trace in Playground or return to Builder to see the executed nodes.

![Recurrent network with a one-round memory](media/network-builder.png)

### Change the computation

Save the graph in Variants as `Six rounds`. Select the memory node and set a different round count, then save `Two rounds` or `Four rounds`. Run the same input again. On **Evaluate a test set**, choose the bundled network test set to compare the saved topologies. All variants share the current model weights.

### How the data were produced

The training axes use the seven values \(-0.9,-0.6,-0.3,0,0.3,0.6,0.9\). The tables are Cartesian products of the relevant two or three axes. For normalized input quantities \(l\) (load), \(a\) (ambient), \(p\) (price) and \(r\) (reserve), the synthetic targets are

\[
h=0.48l+0.28a+0.12la,\qquad b=0.54r-0.28p.
\]

For each independent controller example, \(c_{\mathrm{prev}}\) is a supplied training input. Its target is \(c=0.50h+0.22b+0.28c_{\mathrm{prev}}\). The assessment targets are \(q=0.52h-0.32c-0.12b\) and \(m=0.50c+0.30b-0.20h\). During execution the graph gives each model its predecessors' predicted values, including the previous cooling value in memory.

The [24 test inputs](../assets/hren/network-test.csv) are distinct four-field inputs generated on a separate grid. One projected budget input pair (0, 0) coincides with a training example for that individual expert. For row \(i=0,\ldots,23\), each external quantity is \(((ki+s)\bmod25-12)/14\), with pairs \((k,s)=(7,2),(11,4),(13,8),(17,1)\) in input order. The expected outputs use six updates of the synthetic controller starting at zero. The complete test rows and their final targets are held outside all model training tables. The reported normalized MAE and RMSE measure the discrepancy from those reference values.

## Learned text response chain

Select **Text flow demo** on Home. The first expert trains on [message-to-intent pairs](../assets/hren/intent.csv) and emits short intent text. The second trains on [intent-to-action pairs](../assets/hren/actions.csv). Their graph connects the output text of the first model directly to the second model's text input. Try `urgent package` or `payment invoice`. Evaluate against [nine separate messages](../assets/hren/text-test.csv).

![The two learned text experts communicate through the graph](media/text-flow-result.png)

This is a bounded small-vocabulary example of composing generative specialists. To create a new pair-trained text model, choose **Text generator** and supply a CSV with `text,response`. Train on representative pairs. In Builder, **Reply tokens** controls the maximum generated tokens for each reply expert in the graph (1–64). The setting defaults to 64 and can reduce the required execution work for shorter replies. An expert may emit an incorrect or short answer, including an empty answer. Inspect intermediate text in the trace and test the model on new prompts.

## Your own signal contracts

Use **Add Expert** and choose the model type. The CSV headers define the names available for connections. Select Dense or Residual MLP, activation and hidden layer widths on the training profile screen. Check **Resource estimate** for the chosen CPU or GPU mode and apply a fitting size suggestion if useful. Each independent expert can use a different architecture. Changing an existing model's architecture requires creating another expert.

```csv
in:load,in:ambient,out:heat
0.0,0.0,0.0
0.5,0.3,0.342
```

A signal classifier uses `label` in the final column. Text classifiers emit the class names as numerical channels in a typed flow. When a downstream expert consumes such a channel, use a class name compatible with a signal field (trimmed, at most 64 bytes, and distinct from the reserved text field). Text generators emit text. An output field can be connected to an input of the same name; use several incoming edges to supply distinct fields. If several models produce the same name, connect a compatible mean or voting aggregator before using the result. The merge operator requires distinct field names.

The input terminal can carry a text string, a JSON object containing numeric fields, or an object with a `text` string alongside numeric fields. Connect the input directly to any expert that needs those external fields. Use an expert's output or a memory node for downstream calculated fields.

A memory node accepts one numeric expert's output. Each request starts with zero named fields. On later rounds it supplies the previous active frame from that source. If the source was inactive on the previous round, that memory has no frame to supply. Place memory on feedback paths. An instantaneous directed cycle remains invalid.

## Compare systems fairly

A flow can be evaluated against a CSV with matching numerical targets or text responses, or class labels for a categorical output. Numeric test columns use `in:…` and `out:…`. Text pairs use `text,response` and categorical text rows use `text,label`. Numeric inputs plus a class use `in:…` and `label`. The test accepts up to 256 rows in flows. A single flow request is limited to 4 billion estimated parameter passes, including all rounds and configured reply-token caps. Evaluation also limits total estimated work to 4 billion parameter passes across rows and graph variants. Reduce the number of variants, rounds, test examples or reply tokens, or select a smaller trained expert if the estimate exceeds the budget.

Report which models were trained, input/output contracts, iteration counts and the selected device. Evaluate on data reserved before fitting. Separate saved projects preserve independent weight snapshots. An execution graph variant preserves its topology, rounds and reply-token limit while sharing the project's current weights.

[Training details](training.md) · [Graph execution](architecture.md) · [Verification](verification.md)
