//! The texts of the space game in Russian, for the Russian edition. They are
//! made in English everywhere, and translated when they are drawn, so that
//! saved games fit both. Where the original has a text, it is that one.

use std::borrow::Cow;
use std::sync::OnceLock;

/// Of the game that is played. There is only one at a time.
static IS_RUSSIAN: OnceLock<bool> = OnceLock::new();

/// Texts may contain texts, as the names of things, and lists of them.
const DEPTH: usize = 12;

/// Tells which edition is played, once.
pub fn choose(is_russian: bool) {
    IS_RUSSIAN.get_or_init(|| is_russian);
}

/// Whether it is the Russian edition.
pub fn is_chosen() -> bool {
    IS_RUSSIAN.get().copied().unwrap_or(false)
}

/// What to show for a text.
pub fn shown(text: &str) -> Cow<'_, str> {
    if is_chosen() {
        translate(text, DEPTH).map_or(Cow::Borrowed(text), Cow::Owned)
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether a text of the game is still partly in English in Russian. A few
/// names are Latin in the original as well.
#[cfg(test)]
pub fn is_missing(text: &str) -> bool {
    const LATIN: [&str; 6] = ["PARKAN", "WANDERER", "RM", "FS", "H", "X"];
    let text = translate(text, DEPTH).unwrap_or_else(|| text.to_owned());
    let words = text.split(|letter: char| !letter.is_ascii_alphabetic());
    words.filter(|word| !word.is_empty()).any(|word| !LATIN.contains(&word))
}

#[cfg(test)]
pub fn has(text: &str) -> bool {
    translate(text, DEPTH).is_some()
}

fn translate(text: &str, depth: usize) -> Option<String> {
    TEXTS.iter().find_map(|(english, russian)| {
        let parts = parts(english, text)?;
        let mut parts = parts.into_iter().map(|part| {
            let inner = depth.checked_sub(1).and_then(|depth| translate(part, depth));
            inner.unwrap_or_else(|| part.to_owned())
        });
        let mut pieces = russian.split("{}");
        let mut result = pieces.next().unwrap_or_default().to_owned();
        for piece in pieces {
            result.push_str(&parts.next().unwrap_or_default());
            result.push_str(piece);
        }
        Some(result)
    })
}

/// What stands for each `{}` of a pattern.
fn parts<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut pieces = pattern.split("{}");
    let mut rest = text.strip_prefix(pieces.next()?)?;
    let mut parts = Vec::new();
    let mut pieces = pieces.peekable();
    while let Some(piece) = pieces.next() {
        // The last piece ends the text.
        let end = if pieces.peek().is_none() {
            rest.strip_suffix(piece)?.len()
        } else {
            rest.find(piece)?
        };
        parts.push(&rest[..end]);
        rest = &rest[end + piece.len()..];
    }
    rest.is_empty().then_some(parts)
}

/// English and Russian, with `{}` for what changes, in the same order in both.
/// The first one that fits counts.
#[rustfmt::skip]
const TEXTS: &[(&str, &str)] = &[
    // Ships.
    ("WELCOME TO OUR PLANET, HUMAN!", "Добро пожаловать на нашу планету!"),
    ("HI! NICE TO SEE YOU! BE CAREFUL!", "Рады видеть тебя живым! Будь осторожен!"),
    ("HOW DO YOU DO? BE CAREFUL WITH MINEFIELD.", "Как дела? Остерегайся, здесь могут быть мины."),
    ("HOPE, YOU'LL AVOID THE MINEFIELD.", "Привет! Надеемся на твою успешную посадку."),
    ("THE LANDING IS FORBIDDEN! GO AWAY!", "Посадка запрещена! Двигай отсюда!"),
    ("GET OUT FROM OUR PLANET! WE'LL KILL YOU!", "Улетай подальше от нашей планеты! Мы убьем тебя!"),
    ("DON'T YOU WISH SOME TROUBLES? YOU'LL GET!", "Ты хочешь неприятностей? Получишь, Хуманоид!"),
    ("YOU ARE NOT ALLOWED TO LANDING! FIGHT!", "Нашествие Хуманов! Требую подкрепления!"),
    ("KEEP YOUR OWN WAY.", "Лети своей дорогой, парень."),
    ("I HAVE NOTHING FOR YOU.", "У меня ничего нет для тебя."),
    ("CONNECTION IS OVER. NOTHING SPECIAL.", "Связь окончена. Ничего конкретного."),
    ("I HAVEN'T TIME FOR YOU. BYE.", "У меня нет времени для разговоров. Пока."),
    ("IT'S BAD TIME FOR YOU, FIGHT AND DIE!", "Настал твой час! Умри, гамбургер!"),
    ("YOU ARE DEAD, PIECE OF MEAT!", "Ты уже мертвый, кусок мяса, ха-ха!"),
    ("OUR PATIENCE IS OVER, HUMAN!", "Ты обидел моего братана, Хуман!"),
    ("PREPARE FOR REINSTALLATION, PARKAN!", "Приготовься к смерти, это будет не больно!"),
    ("HEY, BOY! WATCH YOUR TARGET!", "Эй, парень! Смотри, куда стреляешь!"),
    ("TO PARKAN'S PILOT - DON'T SHOOT ME!", "Кто там в Паркане! Не стреляй в меня!"),
    ("OH-H! YOU CAN KILL ME!", "О-оох! Ты так можешь убить меня!"),
    ("WHAT THE HELL ARE YOU DOING?!", "Какого черта ты делаешь?! Есть кто дома?"),
    ("PREPARE TO DIE, ANIMAL!", "Зря ты сюда прилетел, животное!"),
    ("TO ALL FIGHTERS: PARKAN'S ARMED ATTACK!", "Всем свободным истребителям: Хуманоидная атака!"),
    ("I'D LIKE TO KILL YOU!", "Думаю, тебя следует уничтожить немедленно!"),
    ("PRAY FOR YOUR LIFE, GUY!", "Молись на свое корыто, сынок!"),
    ("OK, CATCH MY CAPSULE, BOY! GOOD LUCK!", "Ok, лови капсулу, парень! Счастливо!"),
    ("WELL, GET MY CAPSULE AND ENJOY!", "Хорошо, Поймай мою капсулу!"),
    ("THANKS FOR BUSINESS! MEET YOU AGAIN!", "Спасибо за покупку! До встречи!"),
    ("CATCH A CAPSULE AND BE HAPPY, BYE!", "Лови посылку и будь счастлив с ней, пока!"),
    ("TO ALL: I SEE THE IMPERIAL FIGHTER PARKAN.", "Всем истребителям: вижу имперский рейдер Паркан."),
    ("INFORMATION REQUEST: PARKAN, ARGUS BASE.", "Запрос на информацию: Паркан, база АРГУС."),
    ("HEY, HUMAN! IT'S A PRIVATE SPACE, BE CAREFUL!", "Эй, человек! Здесь частная территория!"),
    ("IMPERIAL FIGHTER? SOMETHING STRANGE HERE...", "Имперский корабль? Давненько не видали..."),
    ("HEY, LET'S GO TO SHOOT PIRATES!", "Эй, давай, уничтожим этих пиратов!"),
    ("PLEASE, HELP US!", "Пожалуйста, помоги нам!"),
    ("WOULD YOU FIGHT FOR US?", "Ты будешь сражаться за нас, человек?"),
    ("IT'S DIFFICULT TASK FOR ME. WOULD YOU HELP?", "Это непростая задача. Поможешь?"),
    ("PLEASE, HELP ME! PIRATE'S ATTACK!", "Пожалуйста, помоги мне! Пираты атакуют!"),
    ("TO ALL SHIPS: AGGRESSIVE PIRATES! HELP!", "Всем, всем: Нападение пиратов! Помогите!!!"),
    ("SOS. SOS. THEY'LL KILL ME!", "SOS. SOS. Они уничтожат меня!!!"),
    ("PARKAN! I NEED YOUR ASSISTANCE!", "Паркан! Мне нужна твоя помощь!"),
    ("HEY, GUY! I HAVE {} FOR ONLY {} FUEL UNITS!", "Эй! У меня есть {} всего за {} ед. топлива!"),
    ("HI, I CAN SELL YOU {} FOR {} FUEL UNITS.", "Привет, есть для продажи {} за {} ед. топлива."),
    ("HELLO! WOULD YOU BUY {} FOR {} FUEL UNITS?", "Человек! Имеется на продажу {} за {} ед. топлива."),
    ("TO GET MY {}, PLEASE, SEND ME {} OF FUEL!", "Если хочешь мой товар: {}, перешли мне {} ед. топлива!"),
    ("SEND ME {} FUEL UNITS, AND WE'LL BE FRIENDS!", "Если отсыпешь {} топлива, тебе ничего не будет!"),
    ("HI! I NEED {} FUEL UNITS, CAN YOU HELP ME?", "Привет! Мне надо {} единиц топлива, можешь помочь?"),
    ("I WANT {} FUEL UNITS AND DON'T AFRAID ME!", "Твоя крыша будет стоить {} единиц топлива! Высылай!"),
    ("I'LL BE YOUR BODYGUARD FOR ONLY {} FUEL UNITS!", "Я буду твоим пацаном всего за {} единиц топлива!"),
    ("HI, I HAVE INFORMATION FOR YOU. COST {} F.U.", "Эй, у меня есть информация. Цена {} ед. топлива."),
    ("SOME NEWS AVAILABLE FOR ONLY {} FUEL UNITS.", "Продается важная информация за {} ед. топлива."),
    ("HEY! PAY ME {} F.U. AND YOU'LL KNOW MORE!", "Заплати {} ед. топлива за интересную информацию!"),
    ("SEND ME {} OF FUEL AND I'LL INFORM YOU!", "Перешли мне {} топлива и получишь ценное известие!"),
    ("SEND US HALF OF YOUR FUEL, {} UNITS, AND WE'LL LEAVE YOU.", "Отдай половину топлива, {} ед., и мы тебя отпустим."),
    // News.
    ("INFORMATION ACCESS DENIED!", "Доступ к информации невозможен!"),
    ("MARKED ENEMY SHIP CAN BE ATTACKED BY MISSILE (ENTER) OR DRONE (INS).", "Помеченный вражеский корабль может быть атакован РАКЕТОЙ (ENTER) или автоматическим боевым ДРОНОМ (INS)."),
    ("MARKED FIGHTING DRONE CAN BE RETURNED ON BOARD (DEL).", "Помеченный ДРОН может быть возвращен из БОЯ на борт для ремонта или ожидания (DEL)."),
    ("DOCKING TO EITHER SHIP IS POSSIBLE ONLY IN LOW GEAR.", "СТЫКОВКА с чужим кораблем или прием ДРОНОВ на борт осуществляется с ограниченной относительной СКОРОСТЬЮ (во избежание повреждений)."),
    ("TO AVOID MISSILE YOU CAN TAKE A SPEED AND LAY MINE (SHIFT).", "Для ухода от вражеских РАКЕТ следует УСКОРИТЬСЯ и выпустить МИНУ (SHIFT), создав ложную цель."),
    ("FUEL IS THE COMMON MEANS OF PAYMENT IN LENTIS SYSTEM. {}", "ТОПЛИВО является универсальной валютой в окрестности секторов ЛЕНТИСА. ТОПЛИВО необходимо для торговли, межзвездных прыжков, питания рабочих роботов на планетах."),
    ("ALL OPERATIONS WITH A PLANET CAN BE FULFILLED VIA COSMOPORT'S COMPUTER.", "Все торговые операции с ПЛАНЕТОЙ или ее колонизация производятся с помощью КОМПЬЮТЕРА космопорта ПЛАНЕТЫ."),
    ("MECHANICAL EMBRYO PLACED ON THE PLANET, STATION OR SHIP WILL TRANSFORM INTO WORKING ROBOT OR PILOT.", "МЕХАНОЗАРОДЫШ, помещенный на планету, станцию или корабль, трансформируется в рабочего РОБОТА или ПИЛОТА."),
    ("TO COLONIZE AN EMPTY (WITHOUT MINERY OR PLANT) PLANET, {}", "Для того чтобы колонизировать ПУСТУЮ (без шахты и завода) планету, необходимо поместить на нее 2 МЕХАНОЗАРОДЫША, используя КОМПЬЮТЕР космопорта."),
    ("FUEL CAN BE PRODUCED AT MINERY.", "ТОПЛИВО производится только на планетах, имеющих ШАХТУ."),
    ("THE MINERY IS GROWING WITH QUANTITY OF ROBOTS WORKING THERE.", "Структура ШАХТЫ зависит от количества работающих РОБОТОВ и наличия Картриджа Геолога."),
    ("TO UPGRADE STRUCTURE OF MINERY, ROBOTS NEED GEOLOG TRANSMOG.", "Для постройки ВТОРОГО штрека ШАХТЫ планете необходим Картридж ГЕОЛОГА. Передача Картриджей осуществляется через КОМПЬЮТЕР космопорта."),
    ("THE MOST EFFICIENT MINERIES ARE ON THE PLANETS WITH GOOD RESOURCES.", "Производительность ШАХТЫ зависит от количества РЕСУРСОВ планеты и количества штреков ШАХТЫ."),
    ("ORBITAL STATIONS T-ORBITERS USUALLY SELL NEWEST INFORMATION. {}", "Орбитальные станции (Т-Орбитеры) часто продают важную информацию. Для покупки надо связаться с ними и послать требуемое количество ТОПЛИВА."),
    ("TRANSPORT SHIPS USUALLY TRADE DIRECTLY IN SPACE. {}", "Транспортные корабли осуществляют торговые операции в космосе. Для покупки надо связаться с ними и послать требуемое количество ТОПЛИВА."),
    ("THE PLANT CAN BE FOUNDED ON THE PLANET WITH ORGANIC.", "Для постройки ЗАВОДА планета должна иметь полностью развитую шахту (не менее пяти штреков) и ресурсы ОРГАНИКИ."),
    ("THE STRUCTURE OF PLANT DEPENDS ON QUANTITY OF ROBOTS THERE.", "Развитие структуры ЗАВОДА зависит от количества работающих РОБОТОВ и наличия необходимых КАРТРИДЖЕЙ."),
    ("TO UPGRADE STRUCTURE, PLANT NEEDS TECHNOLOG, ENGINEER AND SCIENTIST TRANSMOGS.", "Для постройки и развития новых цехов ЗАВОДА на планете необходимы Картриджи ТЕХНОЛОГА, ИНЖЕНЕРА и УЧЕНОГО."),
    ("YOU CAN REPAIR YOUR SHIP AT THE PLANT WITH AT LEAST ONE WORKSHOP.", "На ЗАВОДЕ, имеющем хотя бы ОДИН ЦЕХ, можно отремонтировать КОРАБЛЬ и поменять Обломки РОБОТОВ на МЕХАНОЗАРОДЫШИ (в пропорции 2:1)."),
    ("PLANT WITH TWO OR MORE WORKSHOPS CAN PRODUCE MISSILES.", "ЗАВОД, имеющий ДВА и более цехов, производит РАКЕТЫ для космических истребителей."),
    ("PLANT WITH FOUR OR MORE WORKSHOPS CAN PRODUCE BATTLE DRONES.", "ЗАВОД, имеющий ЧЕТЫРЕ и более цехов, производит автоматические боевые корабли - ДРОНЫ."),
    ("PLANT WITH EIGHT WORKSHOPS CAN PRODUCE GUARD AND TRANSPORT SHIPS.", "ЗАВОД, имеющий ВОСЕМЬ цехов, способен производить космические КОРАБЛИ."),
    ("THERE IS ONE MORE SECTOR (RED) IN LENTIS. {}", "ВНИМАНИЕ! В пространстве ЛЕНТИСА есть еще один сектор - КРАСНЫЙ. Наконец мы нашли СУПЕРДЖАМПЕР, чтобы прыгнуть туда. Но Гегемаунт уничтожил наш корабль и охотится за нами. Сегодня мы включаем наш прибор, чтобы выдать наше местоположение. Найдите СУПЕРДЖАМПЕР, который мы спрячем в ядерном реакторе, и поймайте Гегемаунта! Теперь я уверен: на базе АРГУС есть предатель! Капитан Костин."),
    ("USE YOUR JUMPER TO MOVE BETWEEN STARS. SWITCH TO STAR MAP FOR IT.", "Для межзвездных прыжков нужен ДЖАМПЕР. Откройте карту звезд."),
    ("ORDER TO ALL HAMMER PILOTS IN SYSTEM: LOOKING FOR JUMPER ON PLANET {}.", "Информация Клана ХАММЕР: На Планете {} обнаружен Джампер. Жду дальнейших распоряжений."),
    ("THE RECOVERY UNIT PLACED ON PLANET {} OF {}.", "Утерян Ремонтный РОБОТ на Планете {} в {}. Нашедшему зарегистрироваться в БД ЛЕНТИС."),
    ("SOMEONE SEEN THE UNKNOWN OBJECT ON PLANET {} OF {}.", "Зарегистрирован артефакт неизвестного происхождения. Планета {} системы {}."),
    ("ORDER FOR CLAN {}: MOVE FOUNDED IN SYSTEM {} ALIEN POWER GENERATOR TO PLANET {}.", "Приказ по Клану {}: Обнаруженный в системе {} неизвестный АГРЕГАТ поместить для исследования на Планету {}."),
    ("TO UPGRADE GUN MOVE TO PLANET {} OF {}.", "Вооружение пиратского крейсера снято и доставлено на Планету {} системы {}."),
    ("ORDER FOR CLAN {}. CHECK THE UNKNOWN OBJECT IN SYSTEM {}, PLANET {}.", "Распоряжение для спецагентов {} системы {}: обеспечить охрану неизвестного прибора на Планете {} вплоть до прибытия экспертов."),
    ("POWERFUL WEAPON WAS DETECTED IN SYSTEM {}.", "В системной БД {} зарегистрирована подпольная торговля ПРОТОННЫМ оружием. Для наведения порядка в систему направлены АСТРОНЫ."),
    ("FROM TRANSPORT IN {}: I'VE SEEN A PART OF ALIEN SHIP.", "Новый сигнал о таинственном артефакте: Транспортом в {} обнаружена недостающая часть. Ведутся поиски двух ранее пропавших частей."),
    ("TRANSPORT REPORT FROM {}, PLANET {}: SUPER WEAPON - LASER GUN!", "БД ЛЕНТИСА получен рапорт Транспортного корабля из {}: На Планете {} заговорщики прячут абсолютно неизвестное супероружие!"),
    ("SYSTEM {}, PLANET {}. SUPER RADAR FOR SALE!", "Система {}, Планета {}: зарегистрирован разбитый А-Крейсер. Уцелевшие составные части, СУПЕРРАДАР, продаются с аукциона."),
    ("HELP! OUR PLANET {} IN {} UNDER ASTRON'S SIEGE! THEY HAVE {} SHIPS. {}", "Помогите! Наша Планета {} из {} захвачена бандитами! Их силы - {} А-Крейсеров. Они требуют наш Силовой ПРОБОЙНИК. Спасите Планету!!!"),
    ("THE PARTS OF THE WANDERER ANSWER A SIGNAL FROM {}.", "Части WANDERER отвечают на сигнал из {}."),
    ("THE TIME MACHINE: PLANET {}, {}.", "Машина Времени: Планета {}, {}."),
    ("TO ALL ASTRON: 100000 TO WHOM DESTROY PARKAN AND BRING ME THE SHIELD PENETRATOR! I'LL WAIT UNTIL DAY {}, IN {}. HEGEMOUNT.", "Всем АСТРОНАМ: 100000 тому, кто уничтожит PARKAN и доставит мне Силовой ПРОБОЙНИК! Я жду до дня {}, в системе {}. Гегемаунт."),
    ("TO HEGEMOUNT: DESTROY PARKAN IMMEDIATELY! ASAP, ELIMINATE SECRET TELEPORT ON PLANET {} IN {}! HIDER. ARGUS BASE.", "Приказ Гегемаунту: Уничтожить ПАРКАН немедленно!!! Взорвать секретный ТЕЛЕПОРТ на Планете {} в системе {}!!! Хайдер. База АРГУС."),
    ("YOU ARE IN THE PAST. HEGEMOUNT STILL WAITS, FOR FIVE HOURS.", "Вы в прошлом. Гегемаунт еще ждет, пять часов."),
    ("NEAREST {}.", "Ближайшие системы: {}."),
    ("ORDER FROM HEGEMOUNT: DESTROY YOUR PLANETARY TELEPORT HALL {}", "Приказ Гегемаунта: Немедленно взорвать Зал Планетарного Телепорта! Уничтожить ПАРКАН и не дать пилоту телепортироваться на АРГУС!!!"),
    ("ORDER FROM HEGEMOUNT: DEFEND YOUR PLANETARY TIME MACHINE {}", "Приказ Гегемаунта: Усилить охрану Планетарной Машины Времени! При появлении ПАРКАНА немедленно уничтожить пилота и вернуть мне Временной активатор!"),
    ("ATTENTION! ORDER FOR LANDING: IMPERIAL SECURITY PROBE FS-12. {}", "ВНИМАНИЕ! Крейсер Имперской Безопасности КБ-12 запрашивает разрешение на посадку. Полковник Хайдер! Ваше положение безнадежно. Предлагаем немедленно отключить защитное поле и добровольно сдаться! Генерал Грач."),
    ("OUR {} IS STOLEN! THIEF IS ONE OF THE PILOTS IN OUR SYSTEM. FIND HIM!", "У нас украли {}! Вор - один из пилотов кораблей в нашей системе. Объявляется розыск!"),
    ("IMPORTANT NEWS: ALL ASTRON'S SHIPS HAVE RECEIVED TOP SECRET INFORMATION!", "Важное сообщение: Все корабли АСТРОНОВ получили СЕКРЕТНУЮ ИНФОРМАЦИЮ!"),
    ("DANGEROUS. HIDDEN PIRATE'S BASE IN SYSTEM: SATELLITE {} OF PLANET {}. {}", "ВНИМАНИЕ! Обнаружена скрытая пиратская база: Спутник {} Планеты {}. Они перепрограммировали наших роботов и используют их как охранников!"),
    ("PLANET WAS ATTACKED BY PIRATES! THEY GRAB OUR FUEL AND DESTROY OUR ROBOTS!", "Пираты опять атаковали планету! Они забрали топливо и повредили наших роботов!"),
    ("THE COLONY NEEDS NOTHING.", "Развитие колонии завершено."),
    ("THE COLONY NEEDS: {}.", "Колонии требуется: {}."),
    ("FUEL OF THE PLANETS. {}.", "НАЛИЧИЕ ТОПЛИВА на планетах. {}."),
    // Missions.
    ("PAYMENT {}: ELIMINATE HUNTERS NEAR {}.", "МИССИЯ. Платим {}: Уничтожить пиратов, нападающих на корабли. {}."),
    ("PAYMENT {}: DEFEND OUR PLANET FROM HUNTERS. ORBIT: 11.000.", "МИССИЯ. Оплата за миссию: {}. Ожидается нападение пиратов. Требуется защита планеты на орбите 11.000."),
    ("AWARD {}: DEFEND ARRIVING TRANSPORT. ORBIT: 10.000.", "МИССИЯ. Вознаграждение: {}. Требуется защита прибывающего транспорта. Орбита 10.000."),
    ("AWARD {}: YOU HAVE TO TRANSFER YOUR 1 MECHANICAL EMBRYO TO DAMAGED TRANSPORT, {}. ELIMINATE ALL PIRATES.", "МИССИЯ. Оплата: {}. Необходимо доставить 1 Механозародыш (из своего инвентаря) на поврежденный транспортный корабль, {}. Убедиться в отсутствии пиратов."),
    ("PAYMENT {}: MOVE THE DAMAGED TRANSPORT TO ORBIT, {}.", "МИССИЯ. Оплата: {}. Поврежден транспортный корабль. Требуется сопровождение до орбиты. {}."),
    ("AWARD {}: PICK UP PILOTS FROM DAMAGED TRANSPORT. DEFEND TRANSPORT FROM HUNTERS. {}.", "МИССИЯ. Награда: {}. Требуется принять пилотов с разбитого транспортного корабля. Защитить транспорт от возможного нападения. {}."),
    ("PAYMENT {}: ORGANIZE COLONY (PLACE 2 OF YOUR MECHANICAL EMBRYOS) ON {}.", "МИССИЯ. Вознаграждение: {}. Колонизация - поместить 2 Механозародыша (из своего инвентаря) на Планету, используя компьютер космопорта. {}."),
    ("THE HUNTERS ARE HERE!", "Пираты здесь!"),
    ("MISSION SUCCESSFUL! YOU GET {} FUEL UNITS.", "Миссия успешно выполнена! Вы получили {} ед. топлива."),
    ("YOUR MISSION FAILED.", "Выполнение миссии невозможно."),
    ("THE NEW PILOT IS ON BOARD.", "Новый пилот на борту."),
    ("THE TRANSPORT FLIES HOME.", "Транспорт летит домой."),
    ("THE PILOTS ARE ON BOARD.", "Пилоты на борту."),
    ("THE SIEGE IS OVER. THE PLANET BELONGS TO THE CLAN OF PARKAN NOW.", "Осада снята. Планета теперь принадлежит клану ПАРКАН."),
    ("A SHIELD PROTECTS THE PLANET. IT TAKES THE SHIELD PENETRATOR TO LAND.", "Планету защищает щит. Для посадки нужен Пробойник Щита."),
    ("{} BELONGS TO THE CLAN OF PARKAN NOW.", "{} теперь принадлежит клану ПАРКАН."),
    // Things.
    ("MISSILE RM1004", "Ракета RM1004"),
    ("MISSILE RM1606", "Ракета RM1606"),
    ("DRONE SKAT", "Дрон: Скат"),
    ("DRONE FLEA", "Дрон: Моль"),
    ("DRONE LEAF", "Дрон: Лист"),
    ("DRONE CAKE", "Дрон: Кекс"),
    ("ROBOT EMBRYO", "Механозародыш"),
    ("ROBOT EMBRYOS", "Механозародыши"),
    ("BROKEN ROBOT", "Обломки робота"),
    ("FUEL", "Топливо"),
    ("GEOLOGIST", "Картридж ГЕОЛОГА"),
    ("TECHNOLOGIST", "Картридж ТЕХНОЛОГА"),
    ("ENGINEER", "Картридж ИНЖЕНЕРА"),
    ("SCIENTIST", "Картридж УЧЕНОГО"),
    ("SMALL JUMPER", "Джампер"),
    ("RECOVERY UNIT", "Ремонтный робот"),
    ("WANDERER PART {}", "Часть от WANDERER {}"),
    ("POWER GENERATOR", "Генератор МОЩНОСТИ"),
    ("NUCLEAR GUN", "Ядерная ПУШКА"),
    ("PROTON GUN", "Протонная ПУШКА"),
    ("LARGE JUMPER", "Суперджампер"),
    ("LASER GUN", "Лазерная ПУШКА"),
    ("SUPER RADAR", "Суперрадар"),
    ("TIME MACHINE KEY", "Временной активатор"),
    ("SHIELD PENETRATOR", "Силовой ПРОБОЙНИК"),
    ("NO ROOM FOR {}", "Нет места: {}"),
    ("PICKED UP: {} {}", "Осуществлен подбор: {} {}"),
    ("NOT FOR SALE", "Не продается"),
    ("NOBODY WANTS THAT HERE", "Здесь это никому не нужно"),
    ("NONE LEFT", "Больше нет"),
    ("NOT ENOUGH FUEL", "Не хватает топлива"),
    ("NO ROOM ON BOARD", "Нет места на борту"),
    // Places.
    ("STAR", "ЗВЕЗДА"),
    ("MOON {} OF PLANET {}. {}", "Спутник {} Планеты {}. {}"),
    ("MOON {} OF PLANET {}", "Спутник {} Планеты {}"),
    ("PLANET {}. {}", "Планета {}. {}"),
    ("PLANET {}; {}", "Планета {}; {}"),
    ("PLANET {}: {}", "Планета {}: {}"),
    ("PLANET: {}", "Планета: {}"),
    ("NO MESSAGES AVAILABLE", "Нет сообщений"),
    ("NOTEBOOK: THE ONE BEFORE", "Записная книжка: назад"),
    ("NOTEBOOK: THE NEXT ONE", "Записная книжка: вперед"),
    ("PLANET {}", "Планета {}"),
    ("SHIP OF CLAN {}. {}", "Корабль клана {}. {}"),
    ("SHIP OF CLAN {}: {}", "Корабль клана {}: {}"),
    ("SHIP OF CLAN {}", "Корабль клана {}"),
    ("BROWN", "ЖЕЛТЫЙ"),
    ("PURPLE", "ПУРПУР"),
    ("GREEN", "ЗЕЛЕНЫЙ"),
    ("BLUE", "СИНИЙ"),
    ("GREY", "СЕРЫЙ"),
    ("RED", "КРАСНЫЙ"),
    ("UNKNOWN", "Неизвестно"),
    ("NOBODY", "Никого"),
    // Groups of stars, with a number or a sector.
    ("LOCKIE {}", "Локис {}"),
    ("BALORE {}", "Вечник {}"),
    ("ARAPHA {}", "Арафа {}"),
    ("ALCONOST {}", "Алконост {}"),
    ("BARDO {}", "Бардо {}"),
    ("SHEOLE {}", "Еливес {}"),
    ("TENOCHE {}", "Теноч {}"),
    ("BEPHIND {}", "Костун {}"),
    ("BEELKIS {}", "Билкис {}"),
    ("VELLES {}", "Веллес {}"),
    ("GESEER {}", "Гейсир {}"),
    ("ASEER {}", "Бабир {}"),
    ("LOWEY {}", "Ловей {}"),
    ("KLURACKAN {}", "Клюракан {}"),
    ("VABOUR {}", "Вабор {}"),
    ("SVENTOWIT {}", "Свентовит {}"),
    ("DARKSHED {}", "Каванах {}"),
    ("LELLIT {}", "Лелит {}"),
    ("KHELL {}", "Хелл {}"),
    ("MILL {}", "Миль {}"),
    ("YAOUK {}", "Ярек {}"),
    ("WYRIY {}", "Вырий {}"),
    ("LKHAMO {}", "Хедун {}"),
    ("METATRONE {}", "Метатрон {}"),
    ("FENREER {}", "Земфис {}"),
    ("MAKHA {}", "Маха {}"),
    ("TAVISCARON {}", "Тавискарон {}"),
    ("DABOUG {}", "Дабог {}"),
    ("SUBDANG {}", "Субданг {}"),
    ("ANGLIBOUL {}", "Англибол {}"),
    ("FREIYA {}", "Фрейдис {}"),
    ("MORRIGAN {}", "Морриган {}"),
    ("DGZALOOT {}", "Джалут {}"),
    ("DODOULA {}", "Суглоба {}"),
    ("AMIDE {}", "Амида {}"),
    ("DKHATOR {}", "Дальтор {}"),
    ("NERTIS {}", "Нертис {}"),
    ("AREOU {}", "Ареол {}"),
    ("HADEER {}", "Бомис {}"),
    ("CRACK {}", "Крокер {}"),
    ("ESIGAME {}", "Есигэйм {}"),
    ("KHUNTIE {}", "Хаузер {}"),
    ("RUIBETSAL {}", "Рубетцаль {}"),
    ("QUEESIN {}", "Квессин {}"),
    ("IRAME {}", "Ирэйм {}"),
    ("LIKHOU {}", "Лихо {}"),
    ("SASIE {}", "Самсон {}"),
    ("SAVITEER {}", "Савитир {}"),
    ("AGEAR {}", "Агишер {}"),
    ("BANSHIE {}", "Гераско {}"),
    ("HAYDOGONE {}", "Ламкор {}"),
    ("HEYLA {}", "Хейла {}"),
    ("PHUTODAMA {}", "Футодама {}"),
    ("USHASE {}", "Мурогон {}"),
    ("ATLE {}", "Оструг {}"),
    ("PHOMORE {}", "Солор {}"),
    ("INTIE {}", "Инти {}"),
    ("YARILLA {}", "Ярилла {}"),
    ("KHOTEY {}", "Чистур {}"),
    ("YAMA {}", "Ямма {}"),
    // The cockpit.
    ("REPAIR", "Ремонт"),
    ("MISSILES", "Ракеты"),
    ("DRONES", "Дроны"),
    ("INFORMATION", "Информация"),
    ("SHIELD", "Защита"),
    ("GUN", "Пушка"),
    ("RADAR", "Радар"),
    ("ENGINE", "Двигатель"),
    ("HULL", "Корпус"),
    ("LIFE", "Жизнь"),
    ("COMPUTER", "Компьютер"),
    ("GYRO", "Гироскоп"),
    ("YOUR SHIP IS LOST", "Корабль уничтожен"),
    ("F9: LOAD   ENTER: START AGAIN", "F9: загрузить   ENTER: повторить сначала"),
    ("STAR: ", "Звезда: "),
    ("DATE: {} TIME: {}", "Дата: {} Время: {}"),
    ("SHIP: {}", "Корабль: {}"),
    ("DRONE: {}", "Дрон: {}"),
    ("O-FIGHTER", "О-Крейсер"),
    ("D-FIGHTER", "Д-Крейсер"),
    ("A-FIGHTER", "А-Крейсер"),
    ("H-FIGHTER", "Н-Крейсер"),
    ("M-FIGHTER", "М-Крейсер"),
    ("X-FIGHTER", "Х-Крейсер"),
    ("T-CRUISER", "T-Круизер"),
    ("T-CARGO", "T-Карго"),
    ("T-ORBITER", "T-Орбитер"),
    ("SKAT", "Скат"),
    ("FLEA", "Моль"),
    ("LEAF", "Лист"),
    ("CAKE", "Кекс"),
    ("SPEED {} OF {}", "Скорость {} из {}"),
    ("SPEED {}", "Скорость {}"),
    ("FUEL {}", "Топливо {}"),
    ("DRONES {}", "Дроны {}"),
    ("HULL {} OF {}", "Корпус {} из {}"),
    ("MINERALS {}", "Ресурсы {}"),
    ("ORGANIC {}", "Органика {}"),
    ("CLAN: {}", "Клан: {}"),
    ("ORBIT: {}; SATELLITES: {}", "Орбита: {}; Спутники: {}"),
    ("MINERY:", "Шахта:"),
    ("PLANT:", "Завод:"),
    ("DISTANCE: {}", "Дистанция: {}"),
    ("AUTOPILOT", "Автопилот"),
    ("{}  DAY {}  {}", "{}  День {}  {}"),
    ("{}: DOCK", "{}: стыковка"),
    ("THE DRONE IS BACK", "Дрон вернулся"),
    ("THE COMPUTER IS FURTHER INSIDE", "Компьютер дальше внутри"),
    ("NO TARGET", "Цель не помечена"),
    ("NOTHING TO PAY, OR NOT ENOUGH FUEL", "Платить не за что, или не хватает топлива"),
    ("AUTOPILOT OFF", "Автопилот ВЫКЛ"),
    ("AUTOPILOT NEEDS A TARGET", "Автопилот: цель не помечена"),
    ("AUTOPILOT ON", "Автопилот ВКЛ"),
    ("SYSTEM {}", "Звезда: {}"),
    ("{}: COMPUTER", "{}: компьютер"),
    ("NOTES", "Сообщения"),
    ("NOTHING YET. ASK SHIPS IN ORBIT FOR INFORMATION.", "Нет сообщений. Спросите корабли на орбите."),
    ("THE SHIELD OF ARGUS IS DOWN. {}", "Щит АРГУСА отключен. Флот Империи входит в систему ЛЕНТИС, полковник Хайдер арестован. Роботы свободны от Гегемаунта. Отличная работа, пилот ПАРКАНА!"),
    // The map.
    ("MAP LEVEL UP (NEEDS JUMPER)", "Карта крупнее (нужен джампер)"),
    ("MAP LEVEL DOWN", "Карта подробнее"),
    ("TURN THE MAP", "Поворот карты"),
    ("JUMP TO MARKED STAR", "Прыжок к выбранной звезде"),
    ("YOU NEED A JUMPER TO SEE THE STARS", "Для карты звезд необходим ДЖАМПЕР"),
    ("JUMP", "ПРЫЖОК"),
    ("SECTOR: {}", "Сектор: {}"),
    ("GROUP: {}", "Созвездие: {}"),
    ("STAR: {}", "Звезда: {}"),
    ("STARS: {}", "Звезд: {}"),
    ("PLANETS: {}", "Планет: {}"),
    ("CLANS:", "Кланы:"),
    ("AVAILABLE FUEL: {}", "Топливо: {}"),
    ("REQUIRED FUEL: {}", "Нужно топлива: {}"),
    ("INFORMATION IS NOT AVAILABLE", "Нет информации"),
    ("NO INHABITANTS DETECTED", "Планеты необитаемы"),
    ("MINES: {}", "Шахты: {}"),
    ("PLANTS: {}", "Заводы: {}"),
    // Computers.
    ("NO COMPUTER HERE. STATIONS HAVE ONE FURTHER INSIDE.", "Здесь нет компьютера. Он дальше внутри станции."),
    ("ROBOTS GUARD THE COMPUTER", "Роботы охраняют компьютер"),
    ("START THE TIME MACHINE", "Включить Машину Времени"),
    ("USE THE TELEPORT", "Включить Телепорт"),
    ("TURN OFF THE SHIELD", "Отключить защитное поле"),
    ("YOURS", "ваш"),
    ("ENEMIES", "враги"),
    ("NEUTRAL", "нейтральный"),
    ("NOBODY'S", "ничья"),
    ("FRIENDS", "друзья"),
    ("CLAN {}: {}. FUEL: {}.", "Клан {}: {}. Топливо: {}."),
    ("MINE: {} OF 5, {} ROBOTS. PLANT: {} OF 8, {} ROBOTS. MINERALS {}, ORGANIC {}.", "Шахта: {} из 5, роботов: {}. Завод: {} из 8, роботов: {}. Ресурсы: {}, органика: {}."),
    // On foot.
    ("ROBOTS HERE: {}   CLEAR: {} OF {}", "Роботов здесь: {}   Очищено: {} из {}"),
    ("YOU ARE DEAD", "Вы погибли"),
    ("LASER", "Лазер"),
    ("AMMO", "Патроны"),
    ("BULLETS", "Снаряды"),
    ("ROCKETS", "Ракеты"),
    ("NO ROBOTS LEFT HERE", "Здесь больше нет роботов"),
    ("THE STATION IS YOURS", "Станция ваша"),
    ("SPARE PARTS", "Запчасти"),
    ("MACHINE GUN AMMO", "Патроны для пулемета"),
    ("CANNON BULLETS", "Снаряды для пушки"),
    ("SAVED", "Игра сохранена"),
    ("LOADED", "Игра загружена"),
    ("NO SAVED GAME", "Нет сохраненной игры"),
    ("THAT DID NOT WORK", "Не получилось"),
    ("CARGO", "Груз"),
    ("CANNOT BE READ", "Не читается"),
    ("THE SAVED GAME IS OF ONE LEVEL ONLY", "Сохранен только один уровень"),
    ("THE SAVED GAME IS OF THE WHOLE GAME", "Сохранена вся игра, а не уровень"),
    ("THE VIEW FOLLOWS ROCKETS AND BULLETS", "Камера летит вместе со снарядом"),
    ("THE VIEW STAYS WITH YOU", "Камера остаётся с вами"),
    ("YOU SEE: FUEL ({} UNITS)", "Вы видите: ТОПЛИВО ({} ед.)"),
    ("YOU SEE: {}", "Вы видите: {}"),
    ("BACK AT THE ENTRANCE", "Вы снова у входа"),
    ("NOT DURING A FIGHT", "Не во время боя"),
    ("ESC: MENU", "ESC: меню"),
    ("NO OPPONENT AVAILABLE", "Оппонент отсутствует"),
    ("NO SHIP SELECTED", "Цель не помечена"),
    ("NO PLANET SELECTED", "Не выбрана планета"),
    ("NO ITEMS AVAILABLE", "Инвентарь отсутствует"),
    ("WALK", "ИДТИ"),
    ("SEND", "СБРОС"),
    ("NO OTHER SHIP NEARBY", "Других кораблей поблизости нет"),
    ("NO SHIPS NEARBY", "Кораблей поблизости нет"),
    ("ON FOOT: W A S D, MOUSE, SPACE, SHIFT", "Пешком: W A S D, мышь, пробел, SHIFT"),
    ("LEFT BUTTON: LASER     RIGHT BUTTON, 1 2 3: OTHER GUNS", "Левая кнопка: лазер     Правая кнопка, 1 2 3: другое оружие"),
    ("SHIELD RECOVERING PROCEDURE STARTED", "Идет восстановление Вашего защитного поля"),
    ("YOUR SHIELD IS RECOVERED", "Защитное поле восстановлено"),
    ("DANGEROUS ZONE: CHEMICAL CONTAMINATION!", "Опасная зона: химическое заражение!"),
    ("DANGEROUS ZONE: RADIOACTIVE CONTAMINATION!", "Опасная зона: радиоактивное заражение!"),
    ("DANGEROUS ZONE: ABNORMAL TEMPERATURE!", "Опасная зона: высокая температура!"),
    ("DANGEROUS ZONE: VIRUS CONTAMINATION!", "Опасная зона: вирусное заражение!"),
    // Keys.
    ("KEYS", "Клавиши"),
    ("IN SPACE", "В космосе"),
    ("ON FOOT", "Пешком"),
    ("MOUSE: TURN     LEFT BUTTON: FIRE     RIGHT BUTTON: FREE THE MOUSE", "Мышь: поворот     Левая кнопка: огонь     Правая кнопка: курсор"),
    ("FREE MOUSE: CLICK A SHIP TO MARK IT, AGAIN TO SHOOT", "С курсором: щелкните корабль, чтобы пометить, еще раз - огонь"),
    ("TO LAND, FLY INTO A PLANET SLOWLY", "Посадка: медленно влететь в планету"),
    ("F8, F9: SAVE, LOAD     ESC: MENU", "F8, F9: сохранить, загрузить     ESC: меню"),
    ("MOUSE: LOOK     WHEEL: OTHER GUN", "Мышь: смотреть     Колесо: другое оружие"),
    ("LEFT BUTTON: LASER     RIGHT BUTTON: OTHER GUN", "Левая кнопка: лазер     Правая кнопка: другое оружие"),
    ("TO TAKE OFF, WALK INTO THE COCKPIT", "Чтобы взлететь, войдите в рубку"),
    ("DEL: THE USUAL KEYS", "DEL: вернуть обычные"),
    ("ESC: BACK", "ESC: назад"),
    ("PRESS THE NEW KEY     ESC: LEAVE IT", "Нажмите новую клавишу     ESC: оставить"),
    ("SPACE", "Пробел"),
    ("ARROW LEFT", "Влево"),
    ("ARROW RIGHT", "Вправо"),
    ("ARROW UP", "Вверх"),
    ("ARROW DOWN", "Вниз"),
    ("NO ENERGY FOR THE GUN", "Пушке не хватает энергии"),
    ("THE GUN IS BROKEN", "Пушка повреждена"),
    ("FIRE", "Огонь"),
    ("LAUNCH A MISSILE", "Пустить ракету"),
    ("OTHER MISSILE", "Другая ракета"),
    ("DROP A MINE", "Поставить мину"),
    ("FASTER", "Быстрее"),
    ("SLOWER", "Медленнее"),
    ("BOOST", "Форсаж"),
    ("TURN LEFT", "Поворот влево"),
    ("TURN RIGHT", "Поворот вправо"),
    ("NOSE UP", "Нос вверх"),
    ("NOSE DOWN", "Нос вниз"),
    ("ROLL LEFT", "Крен влево"),
    ("ROLL RIGHT", "Крен вправо"),
    ("NEXT SHIP", "Следующий корабль"),
    ("SHIP BEFORE", "Предыдущий корабль"),
    ("SHIP AHEAD", "Корабль впереди"),
    ("NEXT PLANET", "Следующая планета"),
    ("DOCK AT A SHIP", "Стыковка с кораблем"),
    ("PAY WHAT A SHIP ASKS", "Отдать, что просят"),
    ("DRONE OUT", "Выпустить дрон"),
    ("DRONE BACK", "Вернуть дрон"),
    ("ENERGY FOR ALL", "Энергия: всем"),
    ("ENERGY: SHIELD", "Энергия: защита"),
    ("ENERGY: GUN", "Энергия: пушка"),
    ("ENERGY: ENGINE", "Энергия: двигатель"),
    ("ENERGY: RADAR", "Энергия: радар"),
    ("ENERGY: SHIELD, GUN", "Энергия: защита, пушка"),
    ("ENERGY: SHIELD, ENGINE", "Энергия: защита, двигатель"),
    ("ENERGY: GUN, RADAR", "Энергия: пушка, радар"),
    ("ENERGY: ENGINE, RADAR", "Энергия: двигатель, радар"),
    ("LOOK BACK", "Смотреть назад"),
    ("OTHER DISPLAY", "Другой дисплей"),
    ("DISPLAY: CONNECTION", "Дисплей: связь"),
    ("DISPLAY: HOLD", "Дисплей: трюм"),
    ("DISPLAY: STAR MAP", "Дисплей: карта"),
    ("DISPLAY: PLANETS", "Дисплей: планеты"),
    ("DISPLAY: DAMAGE", "Дисплей: повреждения"),
    ("DISPLAY: TARGET", "Дисплей: цель"),
    ("DISPLAY: MENU", "Дисплей: меню"),
    ("HIDE THE COCKPIT", "Убрать кабину"),
    ("AHEAD", "Вперед"),
    ("BACKWARDS", "Назад"),
    ("TO THE LEFT", "Влево"),
    ("TO THE RIGHT", "Вправо"),
    ("JUMP UP", "Прыжок"),
    ("RUN; SPYGLASS", "Бег; стоя - приближение"),
    ("LIE DOWN, STAND UP", "Лечь, встать"),
    ("CLIMB A WALL", "Лезть на стену"),
    ("MACHINE GUN", "Пулемет"),
    ("CANNON", "Пушка"),
    ("VIEW ALONG WITH ROCKETS", "Камера за снарядом"),
    ("AIM MARK", "Прицел"),
    ("HELMET", "Шлем"),
    ("FULL BRIGHTNESS", "Полная яркость"),
    ("MUSIC", "Музыка"),
    ("STUCK: TO THE ENTRANCE", "Застряли: ко входу"),
    // Options.
    ("VIEW: HELMET", "Вид: шлем"),
    ("VIEW: WITHOUT HELMET", "Вид: без шлема"),
    ("AIM MARK: ON", "Прицел: есть"),
    ("AIM MARK: OFF", "Прицел: нет"),
    ("BRIGHTNESS: FULL", "Яркость: полная"),
    ("BRIGHTNESS: NORMAL", "Яркость: обычная"),
    ("MUSIC: {}%", "Музыка: {}%"),
    ("SOUND: {}%", "Звук: {}%"),
    ("MOUSE SPEED: {}%", "Скорость мыши: {}%"),
    ("MOUSE UP: LOOK DOWN", "Мышь вверх: смотреть вниз"),
    ("MOUSE UP: LOOK UP", "Мышь вверх: смотреть вверх"),
    ("WINDOW: WHOLE SCREEN", "Окно: весь экран"),
    ("WINDOW: NORMAL", "Окно: обычное"),
    ("FILMS AT THE START: ON", "Ролики в начале: да"),
    ("FILMS AT THE START: OFF", "Ролики в начале: нет"),
    ("CHANGE THE KEYS", "Назначить клавиши"),
    ("E: COMPUTER     TO TAKE OFF, WALK INTO THE COCKPIT", "E: компьютер     Чтобы взлететь, войдите в рубку"),
    ("THE COMPUTER IS NEAR", "Компьютер рядом"),
    ("CLICK TO STEER", "Щелкните, чтобы управлять"),
    ("PARKAN", "Паркан"),
    ("ARGUS", "Аргус"),
    ("XENORD", "Ксенор"),
    ("MATUBO", "Матубо"),
    ("HAMMER", "Хаммер"),
    ("ASTRON", "Астрон"),
    ("DAGGER", "Даггер"),
    ("OBERON", "Оберон"),
    ("PARKAN. {}", "ПАРКАН. {}"),
    // What can be clicked.
    ("LAUNCH DRONE VS MARKED TARGET", "Запуск Дрона против помеченной цели"),
    ("RETURN THE MARKED DRONE", "Возврат боевого дрона"),
    ("DAMAGE/REPAIR INDICATOR", "Индикатор Повреждений/Ремонта"),
    ("ENERGY ON SHIELD", "Энергия на ЗАЩИТУ"),
    ("ENERGY ON SHIELD + GUN", "Энергия на ЗАЩИТУ и ПУШКИ"),
    ("ENERGY ON GUN", "Энергия на ПУШКИ"),
    ("ENERGY ON SHIELD + ENGINE", "Энергия на ЗАЩИТУ и ДВИГАТЕЛЬ"),
    ("ENERGY ON ENGINE", "Энергия на ДВИГАТЕЛЬ"),
    ("ENERGY ON ENGINE + RADAR", "Энергия на ДВИГАТЕЛЬ и РАДАР"),
    ("ENERGY ON RADAR", "Энергия на РАДАР"),
    ("ENERGY ON RADAR + GUN", "Энергия на РАДАР и ПУШКИ"),
    ("ENERGY DISTRIBUTOR", "Распределение Энергии"),
    ("THE SPEED OF PARKAN", "Скорость ПАРКАНА"),
    ("BACK/FRONT VIEW", "Задний/Передний вид"),
    ("AUTOPILOT ON/OFF", "Автопилот ВКЛ/ВЫКЛ"),
    ("MISSILE SWITCH: RM1004", "Переключение Ракет: RM1004"),
    ("MISSILE SWITCH: RM1606", "Переключение Ракет: RM1606"),
    ("DOCKING", "Стыковка"),
    ("CONNECTION", "Связь"),
    ("SEND WHAT IS ASKED FOR", "Отправить, что просят"),
    ("THE ONE BEFORE", "Предыдущее"),
    ("THE NEXT ONE", "Следующее"),
    ("INVENTORY", "Инвентарь"),
    ("NAVIGATION", "Навигация"),
    ("PLANETS", "Планеты"),
    ("DAMAGE", "Повреждения"),
    ("TRACKING", "Сканер Цели"),
    ("GO INSIDE PARKAN", "Выход из Рубки"),
    // Lists, after everything else.
    ("REPAIR: {}; {}", "ремонт - {}; {}"),
    ("MISSILES: {}; {}", "ракеты - {}; {}"),
    ("DRONES: {}; {}", "дроны - {}; {}"),
    ("REPAIR: {}", "ремонт - {}"),
    ("MISSILES: {}", "ракеты - {}"),
    ("DRONES: {}", "дроны - {}"),
    ("INFORMATION: {}", "информация - {}"),
    // Lists, when nothing else fits.
    ("{}, {}", "{}, {}"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn russian(text: &str) -> Option<String> {
        translate(text, DEPTH)
    }

    #[test]
    fn texts_inside_of_texts_are_translated() {
        let offer = "HEY, GUY! I HAVE LASER GUN FOR ONLY 500 FUEL UNITS!";
        let expected = "Эй! У меня есть Лазерная ПУШКА всего за 500 ед. топлива!";
        assert_eq!(russian(offer).as_deref(), Some(expected));
        assert_eq!(russian("PLANET 3: 40").as_deref(), Some("Планета 3: 40"));
        let news = "PLANET 3. NEAREST REPAIR: ATLE 1; DRONES: YAMA 3; INFORMATION: AMIDE 1.";
        let expected = "Планета 3. Ближайшие системы: ремонт - Оструг 1; дроны - Ямма 3; информация - Амида 1.";
        assert_eq!(russian(news).as_deref(), Some(expected));
        let fuel =
            "MOON 2 OF PLANET 4. FUEL OF THE PLANETS. PLANET 1: 92; PLANET 2: 27; PLANET 3: 0.";
        let expected = "Спутник 2 Планеты 4. НАЛИЧИЕ ТОПЛИВА на планетах. \
                        Планета 1: 92; Планета 2: 27; Планета 3: 0.";
        assert_eq!(russian(fuel).as_deref(), Some(expected));
        assert_eq!(russian("Привет"), None);
        let arrival = "PLANET 3. THE COMPUTER IS FURTHER INSIDE";
        assert_eq!(russian(arrival).as_deref(), Some("Планета 3. Компьютер дальше внутри"));
        let ship = "SHIP OF CLAN HAMMER. THE COMPUTER IS NEAR";
        assert!(!is_missing(ship), "{:?}", russian(ship));
        let needs = "THE COLONY NEEDS: ROBOT EMBRYOS, ENGINEER, GEOLOGIST.";
        assert!(!is_missing(needs), "{:?}", russian(needs));
        assert_eq!(russian("VELLES 5").as_deref(), Some("Веллес 5"));
        assert_eq!(russian("HADEER BROWN").as_deref(), Some("Бомис ЖЕЛТЫЙ"));
    }

    #[test]
    fn patterns_fit_whole_texts() {
        assert_eq!(parts("A {} B {}", "A 1 B 2"), Some(vec!["1", "2"]));
        assert_eq!(parts("A {}", "A "), Some(vec![""]));
        assert_eq!(parts("A", "A B"), None);
        assert_eq!(parts("{} B", "1 C"), None);
    }

    #[test]
    fn both_languages_have_the_same_gaps() {
        for (i, (english, russian)) in TEXTS.iter().enumerate() {
            let count = |text: &str| text.matches("{}").count();
            assert!(count(russian) <= count(english), "{english}");
            assert!(TEXTS[..i].iter().all(|(other, _)| other != english), "{english} twice");
            // Nothing before it takes its place.
            let first = TEXTS.iter().position(|(other, _)| parts(other, english).is_some());
            assert_eq!(first, Some(i), "{english}");
        }
    }
}
