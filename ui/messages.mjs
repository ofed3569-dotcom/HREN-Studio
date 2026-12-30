// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

export function errorMessage(code, t){
  const messages={
    busy:['Wait for the current task to finish.','Дождитесь окончания операции.'],
    input:['Enter a shorter, nonempty text.','Введите непустой текст меньшей длины.'],
    name:['Use a name between 1 and 64 characters.','Введите название длиной от 1 до 64 символов.'],
    duplicate_name:['An expert already has this name.','Эксперт с таким именем уже есть.'],
    open:['Could not open this file. Check its location and permissions.','Не удалось открыть файл. Проверьте путь и права доступа.'],
    extension:['Choose a file with the requested extension.','Выберите файл с указанным расширением.'],
    exists:['This file exists. Choose a new name.','Такой файл уже есть. Измените имя.'],
    write:['Could not save. Check the folder permissions and free space.','Не удалось сохранить файл. Проверьте права на запись и свободное место.'],
    corrupt:['Damaged or unsupported file. The current project is unchanged.','Файл повреждён или имеет другой формат. Текущий проект сохранён в памяти.'],
    version:['Unsupported project version.','Эта версия проекта не поддерживается.'],
    size:['File or training set exceeds the size limit.','Превышен допустимый размер файла или набора данных.'],
    memory:['Insufficient available RAM. Try a smaller dataset.','Недостаточно свободной памяти. Уменьшите объём данных.'],
    checkpoint:['Could not write a checkpoint. Check free disk space.','Не удалось записать контрольную точку. Проверьте место на диске.'],
    csv:['Use UTF-8 CSV with a text,label header and at least two classes.','Нужен CSV в UTF-8 с заголовком text,label и минимум двумя классами.'],
    config:['Check the training settings and their ranges.','Проверьте параметры обучения и их диапазоны.'],
    train:['Training failed. Check the dataset and reduce the learning rate.','Обучение прервано. Проверьте данные и уменьшите скорость обучения.'],
    dataset:['Select a valid labeled dataset.','Выберите набор текстов с метками.'],
    model:['This is not a valid Studio classifier.','Файл не содержит корректной модели Studio.'],
    limit:['This project supports up to 24 experts.','В проект можно добавить до 24 экспертов.'],
    node:['Invalid node or position.','Недопустимый узел или положение.'],
    edge:['Check for duplicate or invalid connections.','Проверьте связи и уберите дубликаты.'],
    graph_limit:['Use at most 96 nodes and 256 connections.','Допустимо до 96 узлов и 256 связей.'],
    terminals:['Add one input and one output.','Добавьте один вход и один выход.'],
    missing_expert:['Use each available expert at most once.','Каждого эксперта можно добавить только один раз.'],
    incompatible:['Check that the class labels match.','Проверьте совпадение меток классов.'],
    ports:['Connect matching ports. Routers accept text, aggregators accept predictions.','Проверьте порты. Маршрутизатор принимает текст, агрегатор принимает прогнозы.'],
    dangling:['Connect every node to the output.','Для каждого узла нужен путь к выходу.'],
    one_input:['Connect one input to each expert and to the output.','У каждого эксперта и выхода должна быть одна входящая связь.'],
    aggregate:['An aggregator needs at least two incoming predictions.','Подключите к агрегатору как минимум два прогноза.'],
    keyword:['Set a keyword for each router.','Задайте ключевое слово для каждого маршрутизатора.'],
    route:['Connect the router input and both branches.','Подключите вход и обе ветви маршрутизатора.'],
    cycle:['Remove loops before running.','Удалите циклы перед запуском.'],
    no_expert:['Add at least one expert.','Добавьте хотя бы одного эксперта.'],
    untrained:['Train this expert first.','Сначала обучите эксперта.'],
    no_result:['No prediction reached the output.','На выход не поступил прогноз.'],
    graph:['Check the graph in Builder.','Проверьте граф в конструкторе.'],
    runtime:['The operation failed. Check the model, available memory and local runtime.','Операция не выполнена. Проверьте модель, свободную память и локальную среду.']
  };
  return t(...(messages[code]||messages.runtime));
}
