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
</p>

<p align="center">
  <a href="#возможности">Возможности</a> · <a href="#пример">Сценарий</a> · <a href="#интерфейс-native">Интерфейс native.</a> · <a href="media/showcase.webp">Открыть анимацию</a> · <a href="media/logo.png">Логотип</a>
</p>

## Возможности

<table>
  <tr><td width="33%" valign="top"><strong>Снимок сразу в буфере</strong><br>Выдели область и вставь скриншот туда, где его ждут.</td><td width="33%" valign="top"><strong>Объясни прямо на снимке</strong><br>Покажи нужное стрелкой или маркером, скрой лишнее размытиями. Фрагмент можно закрепить поверх окон.</td><td width="33%" valign="top"><strong>Запиши то, что сложно показать одним кадром</strong><br>Сними область со звуком, обрежь запись и сохрани её в MP4 или GIF. Для длинной страницы есть снимок с прокруткой.</td></tr>
</table>

## Пример

**Снимок в сообщение.** Открой панель захвата, выбери «Разметка», выдели область, скрой лишнее кистью размытия и нажми «В буфер».

**Запись в GIF.** Выбери «Видео», укажи область и источники звука. После остановки выбери фрагмент на шкале, формат и качество экспорта.

## Интерфейс native.

- **Захват и разметка.** Режимы подписаны в панели захвата. Инструменты разметки сгруппированы по задачам, а копирование выделено цветом.
- **Запись и экспорт.** Управление записью остаётся рядом с областью съёмки. В окне экспорта шкала и запись слева, формат, качество и действия с файлом справа.
- **Настройки и установка.** Настройки захвата, записи и Windows собраны в отдельных карточках. Значок Среза используется в приложении и установщике. В трее у записи и обновления свои индикаторы.

<p align="center">
  <img src="docs/native-settings.webp" alt="Настройки Среза в стиле native." width="780">
</p>

<details>
<summary>Установщик</summary>
<br>
<p align="center"><img src="docs/native-setup.webp" alt="Установщик Среза в стиле native." width="780"></p>
</details>

## Сборка

Скрипт [scripts/build-release.sh](scripts/build-release.sh) собирает Srez Setup и MSI для Windows x64 на Linux с Rust, WiX-совместимыми инструментами и NASM. Исходники утилиты лежат в `srez/`, общий рендер интерфейса — в `srez-ui/`, установщик — в `srez-setup/`.

Установщик стабильной версии доступен на [старой странице выпусков](https://github.com/svlktv/srez/releases).

## В составе native.

[Clip](https://github.com/native-rs/clip)

[Весь каталог](https://github.com/native-rs#компоненты)
