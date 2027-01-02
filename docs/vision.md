# Visual tokens for photos and video

HREN Studio 0.5.0 can use a pretrained image transformer as a local feature extractor. An expert learns your classes or a prediction task from the representation of a photo. [Инструкция на русском](#по-русски).

## Try a classifier

1. Put PNG, JPEG or BMP images in one subfolder per class, for example `parts/bolt` and `parts/nut`. Use multiple different examples per class. Keep a few separate photos for testing.
2. In **Experts → Add Expert** choose **Signal classifier**. On the data step, expand **DeiT Tiny visual encoder**.
3. Choose **Download 22.9 MB from Hugging Face** or select the exact [model.safetensors](https://huggingface.co/timm/deit_tiny_patch16_224.fb_in1k/resolve/80e968688553f219e4a86f940ed945a23709c16f/model.safetensors) from disk. Studio verifies the size and SHA-256 hash before installing. The model stays available offline.
4. Choose **Class folders**, select the parent folder `parts`, review the class counts, select the training profile and train. Use a validation split when you have enough distinct examples.
5. In **Playground**, select the expert, load a separate photo and run the test. The result shows your own classes. Try another image from a different class. One successful prediction is insufficient to measure accuracy.

To use the trained expert in a graph, connect **Input → Classifier → Output**. The image control also works when a compatible visual expert is directly connected to the input of the selected graph. Branches can use the same image together with additional named signals or text. The 192 fields carry one image at a time. A downstream signal expert can use class scores by name, or pass its own 192-component prediction to a compatible classifier. Compare each stage with a direct test before relying on its output.

## Learning without manual labels

Choose **Signal regression** and expand the same section on the data step.

| Source | Input | Learning target |
|---|---|---|
| Image folder | Image with 49 of 196 patches masked | Original image representation |
| Folder of video frames | First frame of a pair | Representation of the second frame |
| Local video file | Earlier sampled frame | Representation of the next sampled frame |

Masking replaces normalized pixel values with zero before patch projection. A deterministic seed derived from the clean descriptor selects positions. A given image produces one pair of descriptors. The ordinary Playground image input always uses a clean image. Use validation loss to measure how well the expert restores masked inputs. The predicted values describe features, not reconstructed pixels.

Ordered folders use filename order. Use zero-padded names such as `0001.jpg`, `0002.jpg`. Local MP4, MOV and AVI files use the installed Windows Media Foundation decoders. Studio samples at most one frame per second for up to two minutes, under the [media limits](training.md). Adjacent pairs do not overlap. The last unpaired frame is skipped. Preparation can be cancelled between image operations. A cancelled import does not replace the previously selected dataset.

## Token format

Open the visual encoder section in **Playground** and choose **Export all visual tokens**. Select one image and a new JSON filename. The UTF-8 file uses format `hren-vision-v1` and includes the model identifier and SHA-256 digest.

| JSON field | Meaning |
|---|---|
| `patches` | 196 vectors of 192 floats after the final layer normalization, in row-major order across a 14 × 14 grid |
| `cls` | 192 raw components of the global class token at the same layer |
| `signal` | L2-normalized CLS, rounded to six decimal places, with keys `deit_000` through `deit_191` |
| `grid`, `patchSize`, `dimensions` | Spatial layout, patch width in pixels and vector width |

The experts consume `signal`. The patch sequence is available for analysis in the export. These are continuous feature vectors. Text generation, captioning and a joint image-language model would require separate training and model support.

## Implementation and privacy

The Rust encoder resizes RGB images bicubically with the shorter side set to 248 pixels, takes a 224 × 224 center crop and applies channel normalization. Objects near the edges can be cropped. Each 16 × 16 patch becomes a 192-component vector. The encoder adds the class token and learned positions, runs 12 transformer blocks with three attention heads each and applies the final layer normalization. It skips the ImageNet classification head. Encoding runs on the CPU. The independently trained expert uses the chosen CPU, GPU or Auto training mode. Its parameter count excludes the shared, frozen encoder.

Studio loads the weights once per preparation job and releases them at the end. The optional download contacts Hugging Face and its delivery network. The local-file option and subsequent encoding work offline. The application stores a verified copy under `%LOCALAPPDATA%\HREN Studio\deit-tiny-21d4764d.safetensors`. Close Studio and remove that file to reclaim disk space. Keep the weights available to encode new photos on another machine. Projects can retain feature vectors, class names and training targets. Handle those files and JSON exports as potentially sensitive data.

[Model and license](licenses.md#optional-visual-encoder) · [Verification](verification.md#version-050)

## По-русски

1. Разложите фотографии по подпапкам, например `Детали/Болт` и `Детали/Гайка`. Оставьте несколько других фотографий для проверки.
2. Откройте **Эксперты → Добавить эксперта → Классификация сигналов**. На шаге выбора данных раскройте **Визуальный энкодер DeiT Tiny**.
3. Скачайте веса через кнопку в программе или укажите локальный файл `model.safetensors` по ссылке выше. Программа проверит контрольную сумму. Для дальнейшей работы сеть не нужна.
4. Нажмите **Папки классов**, укажите общую папку `Детали` и запустите обучение. Энкодер вычисляет признаки на CPU. Для самого эксперта можно выбрать CPU, GPU или автоматический режим.
5. В **Тестировании** выберите эксперта, загрузите отложенное фото и запустите проверку. В конструкторе соедините вход, классификатор и выход. Для проверки всей цепочки выберите текущий граф.

Для работы без разметки выберите **Регрессия сигналов**. В режиме фотографий эксперт учится восстанавливать признаки исходного снимка по изображению с закрытой четвертью участков. Для кадров и видео он предсказывает признаки следующего кадра. Кадры из папки обрабатываются попарно в порядке имён, поэтому нумеруйте файлы с ведущими нулями.

В разделе тестирования можно экспортировать все 196 векторов участков изображения и общий вектор CLS в JSON. Входом эксперта служат 192 нормированных компонента CLS. Генерации изображений или текстовых описаний в этой версии нет. Исходные фото и видео программа обрабатывает локально. В проекте сохраняются признаки и метки классов. Перед передачей проекта другому человеку проверьте его содержимое.
