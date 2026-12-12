<picture>
  <source media="(prefers-color-scheme: dark)" srcset="media/srez-dark.svg">
  <img src="media/srez-light.svg" alt="Срез — снимки, разметка и запись экрана" width="100%">
</picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.svg"><img src="media/logo-light.svg" width="24" height="24" alt=""></picture> Сними нужное, отметь важное и сразу вставь результат в чат.

**[Скачать для Windows x64](https://github.com/native-rs/srez/releases/download/v0.1.12/SrezSetup-0.1.12-x64.exe)** · [Снимки интерфейса](#интерфейс-native) · [Каталог native.](https://github.com/native-rs#компоненты)

Сборка 0.1.12 доступна участникам репозитория. Встроенная проверка обращается к [публичным выпускам](https://github.com/svlktv/srez/releases). Для обновления закрытой сборки открой [выпуски native-rs](https://github.com/native-rs/srez/releases).

В Preview 0.1.16 настройки разделены на «Захват», «Запись» и «Windows». Используй Ctrl+Tab и Ctrl+Shift+Tab для перехода между ними. Ссылка «История Clip» появляется при доступном Clip. Панели захвата, закрепления и экспорта учитывают тему Core.

В этой ветке из трея можно открыть установленные Clip и Hub. Когда снимок скопирован, Срез сообщает запущенному Clip номер изменения буфера. Изображение остаётся в системном буфере, отдельный файл для передачи не создаётся. Отключение связи в Hub сохраняет обычное копирование Windows.

## Что можно сделать

| Задача | Как это работает |
| --- | --- |
| Отправить снимок | Выдели часть экрана, Срез скопирует её в буфер. |
| Показать, куда смотреть | Добавь стрелку, текст или маркер. Чувствительные данные можно скрыть размытиями или маской. |
| Записать действие | Выбери область, запиши её со звуком, обрежь запись и скопируй или сохрани MP4 либо GIF. |
| Снять длинную страницу | Выдели видимую часть и запусти захват с прокруткой. |
| Держать снимок перед глазами | Закрепи его поверх окон. В закреплённом снимке можно менять масштаб и открывать разметку. |

## Интерфейс native.

В [тестовой сборке 0.1.13](https://github.com/native-rs/srez/actions/runs/48963038222/artifacts/16611888518) настройки и мастер установки следуют теме Windows. Архив `srez-setup-windows-x64` содержит EXE, MSI и SHA-256. В [установщике 0.1.12](https://github.com/native-rs/srez/releases/tag/v0.1.12) ещё используется прежняя палитра.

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
<summary>Разметка и экспорт записи</summary>
<br>
<p><img src="docs/editor.png" alt="Разметка выделенной области" width="616"></p>
<p><img src="docs/export.png" alt="Экспорт записи с выбором формата и обрезкой" width="718"></p>
</details>

## Сборка

Скрипт [scripts/build-release.sh](scripts/build-release.sh) собирает Срез, мастер установки и MSI для Windows x64 на Linux с Rust, WiX-совместимыми инструментами и NASM. Приложение лежит в `srez/`, общий рендер интерфейса — в `srez-ui/`, мастер установки — в `srez-setup/`.

Знак Design для трея, настроек и мастера установки в обеих темах собирает [scripts/render-srez-mark.py](scripts/render-srez-mark.py).

Палитры настроек Среза и Setup собираются из обеих тем [design](https://github.com/native-rs/design). При обновлении токенов выполни `python scripts/sync-palette.py ../design/tokens/native-ui.v2.json`. Для проверки добавь `--check`. Сборка использует готовый файл `srez-ui/src/palette.rs`. Цвета снимков и инструментов рисования не зависят от темы.
