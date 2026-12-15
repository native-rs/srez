<picture>
  <source media="(prefers-color-scheme: dark)" srcset="media/srez-dark.svg">
  <img src="media/srez-light.svg" alt="Срез — снимки, разметка и запись экрана" width="100%">
</picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.svg"><img src="media/logo-light.svg" width="24" height="24" alt=""></picture> Сними нужное, отметь важное и сразу вставь результат в чат.

**[Скачать Срез 0.1.18 Preview для Windows 11 x64](https://github.com/native-rs/srez/releases/download/v0.1.18/Srez-Preview-Setup-0.1.18-x64.exe)** · [SHA-256](https://github.com/native-rs/srez/releases/download/v0.1.18/Srez-Preview-Setup-0.1.18-x64.exe.sha256) · [Все выпуски](https://github.com/native-rs/srez/releases) · [Снимки интерфейса](#интерфейс-native) · [Каталог native.](https://github.com/native-rs#компоненты)

Предыдущий [стабильный выпуск 0.1.12](https://github.com/native-rs/srez/releases/tag/v0.1.12) доступен отдельно.

### Первый снимок

1. Запусти Срез и нажми **Win + Shift + S**. Если сочетание осталось у «Ножниц», открой захват из трея. Текущие клавиши видны в настройках.
2. Выбери **Снимок** и выдели область. Над ней появятся размер и переключатель режимов, под ней — инструменты разметки.
3. Выбери стрелку, проведи от начала к концу и нажми **Enter** или **Копировать**. Вставь снимок через **Ctrl + V**. Чтобы сохранить PNG, нажми **Ctrl + S**.

<p align="center"><img src="docs/editor.png" alt="Две панели вокруг выделения в Срезе на Windows" width="598"></p>

При чистой установке Срез открывает разметку после выделения. Для мгновенного копирования выбери **В буфер** перед выделением. При обновлении сохраняется выбранный режим.

Настройки разделены на «Захват», «Запись» и «Windows». Используй Ctrl+Tab и Ctrl+Shift+Tab для перехода между ними. Ссылка «История Clip» появляется при доступном Clip. Панели захвата, закрепления и экспорта учитывают тему Core.

В этой ветке из трея можно открыть установленные Clip и Hub. Когда снимок скопирован, Срез сообщает запущенному Clip номер изменения буфера. Изображение остаётся в системном буфере, отдельный файл для передачи не создаётся. Отключение связи в Hub сохраняет обычное копирование Windows.

## Что можно сделать

| Задача | Как это работает |
| --- | --- |
| Отправить снимок | Выдели часть экрана и нажми Enter. В режиме «В буфер» достаточно выделения. |
| Показать, куда смотреть | Добавь стрелку, текст или маркер. Чувствительные данные можно скрыть размытиями или маской. |
| Записать действие | Выбери область, запиши её со звуком, обрежь запись и скопируй или сохрани MP4 либо GIF. |
| Снять длинную страницу | Выдели видимую часть и запусти захват с прокруткой. |
| Держать снимок перед глазами | Закрепи его поверх окон. В закреплённом снимке можно менять масштаб и открывать разметку. |

## Интерфейс native.

В Preview 0.1.18 можно выбрать системную, светлую или тёмную тему через Hub.

Захват запускается из трея или горячей клавишей. Выбери область, чтобы скопировать снимок, открыть разметку или начать запись.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/settings-dark.png">
    <img src="docs/settings.png" alt="Настройки записи в Срезе" width="672">
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/setup-dark.png">
    <img src="docs/setup.png" alt="Мастер установки Среза" width="518">
  </picture>
</p>

<details>
<summary>Экспорт записи</summary>
<br>
<p><img src="docs/export.png" alt="Экспорт записи с выбором формата и обрезкой" width="718"></p>
</details>

## Сборка

Скрипт [scripts/build-release.sh](scripts/build-release.sh) собирает Срез, мастер установки и MSI для Windows x64 на Linux с Rust, WiX-совместимыми инструментами и NASM. Приложение лежит в `srez/`, общий рендер интерфейса — в `srez-ui/`, мастер установки — в `srez-setup/`.

Знак Design для трея, настроек и мастера установки в обеих темах собирает [scripts/render-srez-mark.py](scripts/render-srez-mark.py).

Палитры настроек Среза и Setup собираются из обеих тем [design](https://github.com/native-rs/design). При обновлении токенов выполни `python scripts/sync-palette.py ../design/tokens/native-ui.v2.json`. Для проверки добавь `--check`. Сборка использует готовый файл `srez-ui/src/palette.rs`. Цвета снимков и инструментов рисования не зависят от темы.
