<p align="center">
  <a href="media/showcase.webp">
    <picture>
      <source media="(prefers-reduced-motion: no-preference)" srcset="media/showcase.webp" type="image/webp">
      <img src="media/showcase.png" alt="Срез · Снимок, разметка и запись в одном движении" width="1160">
    </picture>
  </a>
</p>

<h1 align="center">Срез · Снимок, разметка и запись в одном движении</h1>

<p align="center">
  Сними нужную часть экрана, покажи, куда смотреть, и вставь результат в чат. Всё из одной панели поверх окна.
</p>

<p align="center">
  <a href="https://github.com/svlktv/srez/releases/latest"><img src="media/cta-1.png" width="190" height="39" alt="Скачать текущий Срез"></a>
  <a href="https://github.com/svlktv/srez"><img src="media/cta-2.png" width="172" height="39" alt="Текущие исходники"></a>
</p>

<p align="center">
  <img src="media/status-1.png" width="93" height="27" alt="Windows 11">
  <img src="media/status-2.png" width="223" height="27" alt="Переход в native. запланирован">
</p>

<p align="center">
  <a href="#возможности">Возможности</a> · <a href="#пример">Сценарий</a> · <a href="#переход-в-native">Переход в native.</a> · <a href="media/showcase.webp">Открыть анимацию</a> · <a href="media/logo.png">Логотип</a>
</p>

## Возможности

<table>
  <tr><td width="33%" valign="top"><strong>Снимок сразу в буфере</strong><br>Выдели область и вставь скриншот туда, где его ждут.</td><td width="33%" valign="top"><strong>Объясни прямо на снимке</strong><br>Покажи нужное стрелкой или маркером, скрой лишнее размытиями. Фрагмент можно закрепить поверх окон.</td><td width="33%" valign="top"><strong>Запиши то, что сложно показать одним кадром</strong><br>Сними область со звуком, обрежь запись и сохрани её в MP4 или GIF. Для длинной страницы есть снимок с прокруткой.</td></tr>
</table>

## Пример

**От выделения до сообщения.** Выдели нужное окно или фрагмент, размой приватные данные и отправь снимок. Для длинного экрана есть съёмка с прокруткой.

<p align="center">
  <a href="https://github.com/svlktv/srez/blob/main/docs/demo.gif"><img src="media/current-app.png" width="920" alt="Захват и разметка в действующем Срезе"></a>
  <br>
  <a href="https://github.com/svlktv/srez/blob/main/docs/demo.gif">Посмотреть запись экрана</a>
</p>

## Переход в native.

В <code>native-rs/srez</code> запланирована новая версия действующего Среза. Основа — существующий инструмент захвата. Под айдентику native. обновим значок, панель захвата, разметку и окно настроек. Сценарии снимка с разметкой, закрепления и записи экрана входят в план переноса.

Установщик и история выпусков пока доступны в [текущем Срезе](https://github.com/svlktv/srez/releases).

## В составе native.

[Clip](https://github.com/native-rs/clip)

[Весь каталог](https://github.com/native-rs#компоненты)
