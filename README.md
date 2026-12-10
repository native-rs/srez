<p align="center">
  <a href="media/showcase.webp">
    <picture>
      <source media="(prefers-reduced-motion: no-preference)" srcset="media/showcase.webp" type="image/webp">
      <img src="media/showcase.png" width="1160" alt="native. / Срез — снимки и запись экрана для Windows">
    </picture>
  </a>
</p>

<h1 align="center">Срез</h1>
<p align="center">Сними нужное, отметь важное и сразу вставь результат в чат.</p>

<p align="center">
  <a href="https://github.com/native-rs/srez/releases/latest"><strong>Скачать Срез для Windows x64</strong></a> ·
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

Захват запускается из трея или горячей клавишей. Выбери область, чтобы скопировать снимок, открыть разметку или начать запись.

<p align="center">
  <img src="docs/native-settings.webp" alt="Настройки захвата в Срезе" width="672">
</p>

<p align="center">
  <img src="docs/native-setup.webp" alt="Мастер установки Среза" width="518">
</p>

## Сборка

Скрипт [scripts/build-release.sh](scripts/build-release.sh) собирает Срез, мастер установки и MSI для Windows x64 на Linux с Rust, WiX-совместимыми инструментами и NASM. Приложение лежит в `srez/`, общий рендер интерфейса — в `srez-ui/`, мастер установки — в `srez-setup/`.

Варианты утверждённого знака для Windows создаёт [scripts/render-srez-mark.py](scripts/render-srez-mark.py).
