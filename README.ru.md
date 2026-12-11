# zigbee2mqtt-rs

[English](README.md) | [Русский](README.ru.md)

Мост Zigbee–MQTT на Rust для OpenWrt на aarch64. Рассчитан на Routerich AX3000 v1 (OpenWrt 24.10.8) с бюджетом адресного пространства 192 MiB и SONOFF Dongle-P (CC2652P, Z-Stack 3.x), сохраняет контракты Node.js Zigbee2MQTT для MQTT, Home Assistant и Windfront, а закреплённые JavaScript-конвертеры устройств исполняет встроенный движок. **Node.js на роутере не нужен.**

В production на эталонном роутере с 2026-12-02: Node.js Zigbee2MQTT удалён, работает только этот мост.

Объём: адаптеры TI Z-Stack (ZNP через последовательный порт или TCP), включая пути Z-Stack 1.2 / CC2531, покрытые кодом и офлайн-тестами. Вне объёма: другие семейства адаптеров, прошивка OTA на оборудовании (реализована только offline), исчерпывающий паритет каталога устройств / Home Assistant / Windfront и произвольные внешние JS-расширения. Подробнее: [статус и ограничения](docs/STATUS.md#limitations).

## Быстрый старт

Двоичные пакеты публикуются в [подписанном opkg-фиде](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages) для `aarch64_cortex-a53`; Windfront UI — отдельный пакет. На роутере убедитесь, что `usign -F -p` выводит отпечаток ключа фида `70a94d533b5a96a5`, прежде чем импортировать ключ:

```sh
wget -O /tmp/z2m-feed.pub https://prizzzrak.github.io/zigbee2mqtt-rs/feed/public.key
usign -F -p /tmp/z2m-feed.pub
opkg-key add /tmp/z2m-feed.pub
printf '\nsrc/gz z2m_rs https://prizzzrak.github.io/zigbee2mqtt-rs/feed\n' >> /etc/opkg/customfeeds.conf
opkg update
opkg install zigbee2mqtt-rs
# optional UI
opkg install zigbee2mqtt-windfront
```

Не отключайте проверку подписей и заранее проверьте свободное место в overlay. Если Node.js Zigbee2MQTT уже установлен, сделайте резервную копию каталога данных и остановите старый сервис; процедура миграции в [руководстве по установке](docs/openwrt-packaging.md) описывает резервные копии, свободное место, эксклюзивный доступ к координатору и откат.

Создайте `/etc/zigbee2mqtt/configuration.yaml` минимум с такими полями:

```yaml
mqtt:
  server: mqtt://192.168.1.10:1883
  base_topic: zigbee2mqtt
serial:
  port: /dev/ttyUSB0
```

При эксклюзивном доступе к координатору запустите сервис:

```sh
/etc/init.d/zigbee2mqtt-rs start
/etc/init.d/zigbee2mqtt-rs enable
```

Модули конвертеров скачиваются по запросу из закреплённого Release и проверяются до активации. `/etc/zigbee2mqtt-rs/mode` задаёт `on-demand` (по умолчанию) или `offline`. Каталог данных, ограничения сервиса, режимы конвертеров, внешние конвертеры и полная схема настроек: [конфигурация и сервис](docs/openwrt-packaging.md#data-and-procd).

## Разработка

Выполните из корня репозитория со стабильной версией Rust:

```sh
cargo build --locked -p z2m-rs
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

Node.js и tsx используются только для офлайн-сравнений с oracle/replay и сборки артефактов; в production-развёртывании их нет.

## Лицензии

Порт на Rust распространяется по [GPL-3.0-only](LICENSE). Компоненты upstream сохраняют свои лицензии: в частности, MIT у herdsman и каталога конвертеров, GPL-3.0-or-later у Windfront. См. [уведомления о сторонних компонентах и их происхождении](THIRD_PARTY_NOTICES.md).

## Благодарности

Репозиторий был создан как форк проекта Криса Ауманна [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs) и теперь развивается самостоятельно. Спасибо Коэну Кантерсу и участникам [Zigbee2MQTT](https://github.com/Koenkk/zigbee2mqtt) за эталон поведения; проектам [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman) и [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters) за протоколы Zigbee и конвертеры устройств; участникам [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) и [Windfront](https://github.com/Nerivec/zigbee2mqtt-windfront).
