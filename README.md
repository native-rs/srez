<p align="center">
  <a href="docs/native-srez.webp">
    <picture>
      <source media="(prefers-reduced-motion: no-preference)" srcset="docs/native-srez.webp" type="image/webp">
      <img src="docs/native-srez.png" width="1120" alt="native. / Срез — снимки и запись экрана для Windows">
    </picture>
  </a>
</p>

<h1 align="center">Срез</h1>
<p align="center">Сними нужное, отметь важное и сразу вставь результат в чат.</p>

<p align="center">
  <a href="https://github.com/svlktv/srez/releases/latest"><strong>Скачать стабильную версию</strong></a> ·
  <a href="#интерфейс-native">Смотреть новый интерфейс</a> ·
  <a href="https://github.com/native-rs">Утилиты native.</a>
</p>

## Что можно сделать

| Задача | Как это работает |
| --- | --- |
| Отправить снимок | Выдели часть экрана, Срез скопирует её в буфер. |
| Показать, куда смотреть | Добавь стрелку, текст или маркер. Чувствительные данные можно скрыть размытиями или маской. |
| Записать действие | Выбери область, запиши её со звуком, обрежь запись и скопируй или сохрани MP4 либо GIF. |
| Снять длинную страницу | Выдели видимую часть и запусти захват с прокруткой. |
| Держать снимок перед глазами | Закрепи его поверх окон. В закреплённом снимке можно менять масштаб и открывать разметку. |

## Интерфейс native.

Белая панель захвата, отдельные инструменты разметки, шкала обрезки под записью. В настройках три вкладки для захвата, записи и Windows.

<p align="center">
  <img src="docs/native-settings.webp" alt="Настройки захвата в Срезе" width="672">
</p>

<details>
<summary>Разметка и экспорт записи</summary>
<br>
<p align="center"><img src="docs/native-editor.webp" alt="Панель разметки выбранной области" width="616"></p>
<p align="center"><img src="docs/native-export.webp" alt="Экспорт записи с обрезкой и выбором формата" width="718"></p>
</details>

<details>
<summary>Настройки записи и установщик</summary>
<br>
<p align="center"><img src="docs/native-settings-video.webp" alt="Настройки записи" width="672"></p>
<p align="center"><img src="docs/native-setup.webp" alt="Окно установки Среза" width="552"></p>
</details>

## Сборка

Скрипт [scripts/build-release.sh](scripts/build-release.sh) собирает Срез, мастер установки и MSI для Windows x64 на Linux с Rust, WiX-совместимыми инструментами и NASM. Приложение лежит в `srez/`, общий рендер интерфейса — в `srez-ui/`, мастер установки — в `srez-setup/`.

Рендер знака и его варианты для Windows создаёт [scripts/render-srez-mark.py](scripts/render-srez-mark.py).
