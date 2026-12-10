# zigbee2mqtt-rs

[English](README.md) | [Русский](README.ru.md)

zigbee2mqtt-rs — мост Zigbee–MQTT для встраиваемых систем Linux с прицелом на OpenWrt на aarch64. Мост и стек Zigbee реализованы на Rust с целью сохранить контракты Node.js Zigbee2MQTT для MQTT, Home Assistant, Windfront и форматов данных. Мост запускает оригинальные JavaScript-конвертеры устройств во встроенном движке; Node.js на роутере не нужен.

## Статус и оборудование

Ядро R1 прошло аппаратную приёмку на Routerich AX3000 v1 (OpenWrt 24.10.8) с SONOFF Dongle-P (CC2652P, Z-Stack 3.x). Прежний откат на Node.js после HIL-2 перекрыт **выполненной миграцией production (2026-12-02)**: пакеты Node.js и `/opt/zigbee2mqtt` удалены, на Routerich работает только `zigbee2mqtt-rs`.

Сейчас в production установлена **0.1.0-rc22-r7** (commit `09659e3`), выкаченная 2026-12-10 с лимитом адресного пространства 192 MiB, JS heap 32 MiB и memory guard; `bridge/state=online`, базовый уровень после старта — ~66 MiB VmSize / ~44 MiB RSS. Живая приёмка P0 2026-12-06 выполнила converter-triggered `device.interview(true)` на реальном железе: отчёты других устройств шли с p50/p95 21 ms, HTTP и health отвечали штатно, RSS оставался около 62 MiB. См. [покрытие конвертеров](docs/converter-coverage-plan.md).

Реализовано семейство адаптеров TI Z-Stack (ZNP через последовательный порт или TCP). Поддержка Z-Stack 1.2, включая CC2531, реализована и покрыта офлайн-тестами; аппаратную приёмку прошёл Dongle-P через последовательный порт. Другие семейства адаптеров не поддерживаются. Проверенные устройства и сценарии API не доказывают полную совместимость с каталогом устройств, Windfront или работающей установкой Home Assistant. Прошивка OTA не входит в проверенный объём.

См. [отчёт о приёмке R1](docs/hil/2026-11-18-final-r1-acceptance.md), [результаты аппаратной проверки конвертеров](docs/hil-readiness.md#12-hil-2-result--2026-11-29), [перечень реализаций Z-Stack](docs/zstack-port-inventory.md) и [план миграции production](docs/migration-production.md).

## Архитектура и конвертеры

- Стек Zigbee на Rust обслуживает транспорт ZNP, обнаружение и опрос устройств через ZDO, сообщения ZCL и модели устройств, конечных точек и групп. Мост работает с MQTT и обнаружением сущностей Home Assistant, а также предоставляет API HTTP/WebSocket для Windfront, который поставляется отдельным пакетом.
- Воркер [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) с ограничениями ресурсов выполняет JavaScript из зафиксированной версии `zigbee-herdsman-converters`. При подборе определения учитываются идентификаторы моделей и отпечатки устройств, в том числе данные производителя и конечных точек. Модули устройств загружаются по необходимости, без загрузки всего каталога.
- Доверенный источник конвертеров — [зафиксированный GitHub Release](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.125.0-zh-11.2.0-abi1) проекта. Манифест из пакета фиксирует размеры и SHA-256 модулей; загруженные файлы проверяются до активации. Офлайн-режим отключает скачивание и использует заранее заполненный проверенный кэш или локальный пакет, собранный с каталогом устройств.
- Если задано `advanced.enable_external_js: true`, можно загрузить один доверенный внешний модуль JavaScript (`.js`, `.cjs` или `.mjs`) из `external_converters/` в каталоге данных. Внешние определения имеют приоритет. Загружайте только доверенный код; поддержка ограничена API встроенного окружения.

См. [документацию артефактов конвертеров и подбора определений](docs/converter-artifact-generator.md) и [описание интеграции с мостом](docs/converter-bridge-integration.md).

## Оценка покрытия upstream (2026-12-06)

Это оценки на основе evidence, а не заявление о полном паритете:

- **Host API конвертеров, используемый закреплённым каталогом: фактически 100%** — реализованы 41/41 метод и 25/25 свойств; для используемых каталогом кластеров, команд и типов ZCL нет пропусков (шесть числовых manufacturer-атрибутов внесены в baseline). Differential replay — `MATCH` на девяти кейсах, golden parity — на всех 36 сценариях, включая внешние Lytko.
- **Отслеживаемые поверхности ядра моста: около 85% `PORTED`** — 58 из 68 строк [parity matrix](docs/parity-matrix.md) имеют статус `PORTED`; 9 частично (включая один доверенный внешний converter-модуль и offline-подсистему OTA, живая приёмка которой заблокирована до появления проверенного устройства; произвольные внешние JS-расширения не поддерживаются), 1 ожидает differential, согласованных исключений поведения нет.
- **Весь upstream-продукт: примерно 60–65%** — поддерживается только семейство адаптеров Z-Stack/ZNP; OTA реализована offline, но не проверена на оборудовании и не включена в production, произвольные внешние JS-расширения не поддерживаются, при этом один доверенный внешний converter-модуль поддерживается. Полный паритет каталога устройств, Home Assistant и Windfront не проверен исчерпывающе. Конвертеры устройств не переписаны на Rust: закреплённый JavaScript исполняется встроенным движком, поэтому «портирование» здесь означает покрытие host API.
- Объём кода (только ориентир): около 70.8k строк Rust без тестов против около 96.8k строк TypeScript в upstream-ядре моста и herdsman.

Счётчики parity matrix — документация, а не метрика покрытия; см. [аудит тестов](docs/test-coverage-audit.md).

## Установка на OpenWrt

Пакеты собираются локально через OpenWrt SDK или публикуются в [репозитории opkg](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages) (мост для `aarch64_cortex-a53` и отдельный пакет Windfront). Настройте [подписанный репозиторий](docs/openwrt-packaging.md#router-setup), выполните `opkg update`/`opkg install` и проверьте версию и SHA-256 перед установкой. Для lazy-загрузчика конвертеров в пакете нужны `manifest.json`, `index.z2idx1` и `graph.json`. Публичный feed содержит `0.1.0-rc22-r7-r1`, собранный из тега `v0.1.0-rc22-r7` 2026-12-10; в production пока работает более ранний локально собранный `0.1.0-rc22-r7` (`09659e3`), пока оператор не выровняет его с пакетом из feed. См. [инструкцию OpenWrt SDK](packaging/openwrt-pkg/README.md) и [Releases](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases).

Для существующей установки перед установкой или запуском моста следуйте [плану миграции production](docs/migration-production.md). Он описывает резервные копии, свободное место, эксклюзивный доступ к координатору и откат.

## Конфигурация и запуск

В OpenWrt каталог данных — `/etc/zigbee2mqtt`. Укажите `mqtt.server`, `mqtt.base_topic` и `serial.port` своей установки в `configuration.yaml`; мост также использует `database.db` и `state.json`. Для пакета SDK укажите в `/etc/zigbee2mqtt-rs/mode` режим `on-demand` (по умолчанию) или `offline`.

На подготовленной системе с эксклюзивным доступом к координатору команда `/etc/init.d/zigbee2mqtt-rs start` запускает сервис, а `/etc/init.d/zigbee2mqtt-rs enable` включает запуск при загрузке. `procd` следит за процессом и применяет параметры перезапуска и ограничения ресурсов пакета SDK. См. [упаковку и настройку сервиса OpenWrt](docs/openwrt-packaging.md).

## Диагностика и воспроизведение

[Удалённая диагностика](docs/observability.md) включается явно. Мост записывает диагностику в NDJSON с удалением секретов и может отправлять её на отдельный HTTPS-коллектор через очереди и локальный буфер ограниченного размера. [Virtual Node Oracle](tools/virtual-node/README.md) воспроизводит записанные или восстановленные сценарии на отдельном сервере или тестовой машине с зафиксированным upstream-стеком Node.js и имитацией Zigbee-окружения, затем сравнивает результаты с Rust. Координатор и production MQTT не требуются.

## Разработка

Выполните из корня репозитория со стабильной версией Rust:

```sh
cargo build --locked -p z2m-rs
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

Зафиксированные версии, тестовые данные и дифференциальные проверки описаны в [оглавлении документации](docs/README.md), [правилах портирования и проверки совместимости](docs/porting-parity.md) и [инструкции по oracle-инструментам](tools/oracle/README.md). Node.js используется для офлайн-сравнений и сборки артефактов; в Rust-развёртывании он не используется как production-сервис.

## Лицензии

Порт на Rust распространяется по [GPL-3.0-only](LICENSE). Компоненты upstream сохраняют свои лицензии: в частности, MIT у herdsman и каталога конвертеров, GPL-3.0-or-later у Windfront. См. [уведомления о сторонних компонентах и их происхождении](THIRD_PARTY_NOTICES.md) и [соответствующие исходники пакетов OpenWrt](docs/openwrt-packaging.md#corresponding-source).

## Благодарности

Репозиторий был создан как форк проекта Криса Ауманна [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs) и теперь развивается самостоятельно. Спасибо Коэну Кантерсу и участникам [Zigbee2MQTT](https://github.com/Koenkk/zigbee2mqtt) за эталон поведения; проектам [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman) и [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters) за протоколы Zigbee и конвертеры устройств; участникам [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) и [Windfront](https://github.com/Nerivec/zigbee2mqtt-windfront).
