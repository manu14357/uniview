//! Names of months and days in the languages a format code may ask for
//! (`[$-407]mmmm`), Japanese eras, and the digits of other scripts.

pub const DBNUM1: u8 = 0x1B;
pub const DBNUM2: u8 = 0x1C;
pub const DBNUM3: u8 = 0x1D;

pub struct Names {
    months: &'static str,
    /// The form used next to a day of the month, where it differs.
    months_of: &'static str,
    months_short: &'static str,
    /// From Sunday.
    days: &'static str,
    days_short: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
}

fn pick(list: &'static str, i: u32) -> &'static str {
    list.split('|').nth(i as usize).unwrap_or("")
}

impl Names {
    /// `with_date`: next to the day of the month, as in "5 января".
    pub fn month(&self, month: u32, with_date: bool) -> &'static str {
        let list = if with_date && !self.months_of.is_empty() { self.months_of } else { self.months };
        pick(list, month.saturating_sub(1))
    }

    pub fn month_short(&self, month: u32) -> &'static str {
        pick(self.months_short, month.saturating_sub(1))
    }

    pub fn day(&self, weekday: u32) -> &'static str {
        pick(self.days, weekday)
    }

    pub fn day_short(&self, weekday: u32) -> &'static str {
        pick(self.days_short, weekday)
    }
}

const fn language(
    months: &'static str,
    months_short: &'static str,
    days: &'static str,
    days_short: &'static str,
    am: &'static str,
    pm: &'static str,
) -> Names {
    Names { months, months_of: "", months_short, days, days_short, am, pm }
}

const ENGLISH: Names = language(
    "January|February|March|April|May|June|July|August|September|October|November|December",
    "Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec",
    "Sunday|Monday|Tuesday|Wednesday|Thursday|Friday|Saturday",
    "Sun|Mon|Tue|Wed|Thu|Fri|Sat",
    "AM",
    "PM",
);

const EAST_ASIAN_MONTHS: &str = "1月|2月|3月|4月|5月|6月|7月|8月|9月|10月|11月|12月";
const CHINESE_MONTHS: &str = "一月|二月|三月|四月|五月|六月|七月|八月|九月|十月|十一月|十二月";

/// By the language part of the Windows language number.
static LANGUAGES: &[(u16, Names)] = &[
    (0x07, language(
        "Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
        "Jan|Feb|Mrz|Apr|Mai|Jun|Jul|Aug|Sep|Okt|Nov|Dez",
        "Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag",
        "So|Mo|Di|Mi|Do|Fr|Sa",
        "AM", "PM",
    )),
    (0x0c, language(
        "janvier|février|mars|avril|mai|juin|juillet|août|septembre|octobre|novembre|décembre",
        "janv|févr|mars|avr|mai|juin|juil|août|sept|oct|nov|déc",
        "dimanche|lundi|mardi|mercredi|jeudi|vendredi|samedi",
        "dim|lun|mar|mer|jeu|ven|sam",
        "AM", "PM",
    )),
    (0x0a, language(
        "enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|octubre|noviembre|diciembre",
        "ene|feb|mar|abr|may|jun|jul|ago|sep|oct|nov|dic",
        "domingo|lunes|martes|miércoles|jueves|viernes|sábado",
        "do|lu|ma|mi|ju|vi|sá",
        "a. m.", "p. m.",
    )),
    (0x10, language(
        "gennaio|febbraio|marzo|aprile|maggio|giugno|luglio|agosto|settembre|ottobre|novembre|dicembre",
        "gen|feb|mar|apr|mag|giu|lug|ago|set|ott|nov|dic",
        "domenica|lunedì|martedì|mercoledì|giovedì|venerdì|sabato",
        "dom|lun|mar|mer|gio|ven|sab",
        "AM", "PM",
    )),
    (0x16, language(
        "janeiro|fevereiro|março|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro",
        "jan|fev|mar|abr|mai|jun|jul|ago|set|out|nov|dez",
        "domingo|segunda-feira|terça-feira|quarta-feira|quinta-feira|sexta-feira|sábado",
        "dom|seg|ter|qua|qui|sex|sáb",
        "AM", "PM",
    )),
    (0x13, language(
        "januari|februari|maart|april|mei|juni|juli|augustus|september|oktober|november|december",
        "jan|feb|mrt|apr|mei|jun|jul|aug|sep|okt|nov|dec",
        "zondag|maandag|dinsdag|woensdag|donderdag|vrijdag|zaterdag",
        "zo|ma|di|wo|do|vr|za",
        "AM", "PM",
    )),
    (0x1d, language(
        "januari|februari|mars|april|maj|juni|juli|augusti|september|oktober|november|december",
        "jan|feb|mar|apr|maj|jun|jul|aug|sep|okt|nov|dec",
        "söndag|måndag|tisdag|onsdag|torsdag|fredag|lördag",
        "sön|mån|tis|ons|tor|fre|lör",
        "fm", "em",
    )),
    (0x06, language(
        "januar|februar|marts|april|maj|juni|juli|august|september|oktober|november|december",
        "jan|feb|mar|apr|maj|jun|jul|aug|sep|okt|nov|dec",
        "søndag|mandag|tirsdag|onsdag|torsdag|fredag|lørdag",
        "sø|ma|ti|on|to|fr|lø",
        "AM", "PM",
    )),
    (0x14, language(
        "januar|februar|mars|april|mai|juni|juli|august|september|oktober|november|desember",
        "jan|feb|mar|apr|mai|jun|jul|aug|sep|okt|nov|des",
        "søndag|mandag|tirsdag|onsdag|torsdag|fredag|lørdag",
        "sø|ma|ti|on|to|fr|lø",
        "AM", "PM",
    )),
    (0x0b, language(
        "tammikuu|helmikuu|maaliskuu|huhtikuu|toukokuu|kesäkuu|heinäkuu|elokuu|syyskuu|lokakuu|marraskuu|joulukuu",
        "tammi|helmi|maalis|huhti|touko|kesä|heinä|elo|syys|loka|marras|joulu",
        "sunnuntai|maanantai|tiistai|keskiviikko|torstai|perjantai|lauantai",
        "su|ma|ti|ke|to|pe|la",
        "ap.", "ip.",
    )),
    (0x15, Names {
        months: "styczeń|luty|marzec|kwiecień|maj|czerwiec|lipiec|sierpień|wrzesień|październik|listopad|grudzień",
        months_of: "stycznia|lutego|marca|kwietnia|maja|czerwca|lipca|sierpnia|września|października|listopada|grudnia",
        months_short: "sty|lut|mar|kwi|maj|cze|lip|sie|wrz|paź|lis|gru",
        days: "niedziela|poniedziałek|wtorek|środa|czwartek|piątek|sobota",
        days_short: "niedz|pon|wt|śr|czw|pt|sob",
        am: "AM", pm: "PM",
    }),
    (0x05, Names {
        months: "leden|únor|březen|duben|květen|červen|červenec|srpen|září|říjen|listopad|prosinec",
        months_of: "ledna|února|března|dubna|května|června|července|srpna|září|října|listopadu|prosince",
        months_short: "led|úno|bře|dub|kvě|čvn|čvc|srp|zář|říj|lis|pro",
        days: "neděle|pondělí|úterý|středa|čtvrtek|pátek|sobota",
        days_short: "ne|po|út|st|čt|pá|so",
        am: "dop.", pm: "odp.",
    }),
    (0x1b, Names {
        months: "január|február|marec|apríl|máj|jún|júl|august|september|október|november|december",
        months_of: "januára|februára|marca|apríla|mája|júna|júla|augusta|septembra|októbra|novembra|decembra",
        months_short: "jan|feb|mar|apr|máj|jún|júl|aug|sep|okt|nov|dec",
        days: "nedeľa|pondelok|utorok|streda|štvrtok|piatok|sobota",
        days_short: "ne|po|ut|st|št|pi|so",
        am: "AM", pm: "PM",
    }),
    (0x0e, language(
        "január|február|március|április|május|június|július|augusztus|szeptember|október|november|december",
        "jan.|febr.|márc.|ápr.|máj.|jún.|júl.|aug.|szept.|okt.|nov.|dec.",
        "vasárnap|hétfő|kedd|szerda|csütörtök|péntek|szombat",
        "V|H|K|Sze|Cs|P|Szo",
        "de.", "du.",
    )),
    (0x18, language(
        "ianuarie|februarie|martie|aprilie|mai|iunie|iulie|august|septembrie|octombrie|noiembrie|decembrie",
        "ian.|feb.|mar.|apr.|mai|iun.|iul.|aug.|sept.|oct.|nov.|dec.",
        "duminică|luni|marți|miercuri|joi|vineri|sâmbătă",
        "dum.|lun.|mar.|mie.|joi|vin.|sâm.",
        "a.m.", "p.m.",
    )),
    (0x1f, language(
        "Ocak|Şubat|Mart|Nisan|Mayıs|Haziran|Temmuz|Ağustos|Eylül|Ekim|Kasım|Aralık",
        "Oca|Şub|Mar|Nis|May|Haz|Tem|Ağu|Eyl|Eki|Kas|Ara",
        "Pazar|Pazartesi|Salı|Çarşamba|Perşembe|Cuma|Cumartesi",
        "Paz|Pzt|Sal|Çar|Per|Cum|Cmt",
        "ÖÖ", "ÖS",
    )),
    (0x19, Names {
        months: "Январь|Февраль|Март|Апрель|Май|Июнь|Июль|Август|Сентябрь|Октябрь|Ноябрь|Декабрь",
        months_of: "января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря",
        months_short: "янв|фев|мар|апр|май|июн|июл|авг|сен|окт|ноя|дек",
        days: "воскресенье|понедельник|вторник|среда|четверг|пятница|суббота",
        days_short: "Вс|Пн|Вт|Ср|Чт|Пт|Сб",
        am: "AM", pm: "PM",
    }),
    (0x22, Names {
        months: "січень|лютий|березень|квітень|травень|червень|липень|серпень|вересень|жовтень|листопад|грудень",
        months_of: "січня|лютого|березня|квітня|травня|червня|липня|серпня|вересня|жовтня|листопада|грудня",
        months_short: "січ|лют|бер|кві|тра|чер|лип|сер|вер|жов|лис|гру",
        days: "неділя|понеділок|вівторок|середа|четвер|п'ятниця|субота",
        days_short: "Нд|Пн|Вт|Ср|Чт|Пт|Сб",
        am: "дп", pm: "пп",
    }),
    (0x02, language(
        "януари|февруари|март|април|май|юни|юли|август|септември|октомври|ноември|декември",
        "яну|фев|мар|апр|май|юни|юли|авг|сеп|окт|ное|дек",
        "неделя|понеделник|вторник|сряда|четвъртък|петък|събота",
        "нед|пон|вт|ср|четв|пет|съб",
        "пр.об.", "сл.об.",
    )),
    (0x08, Names {
        months: "Ιανουάριος|Φεβρουάριος|Μάρτιος|Απρίλιος|Μάιος|Ιούνιος|Ιούλιος|Αύγουστος|Σεπτέμβριος|Οκτώβριος|Νοέμβριος|Δεκέμβριος",
        months_of: "Ιανουαρίου|Φεβρουαρίου|Μαρτίου|Απριλίου|Μαΐου|Ιουνίου|Ιουλίου|Αυγούστου|Σεπτεμβρίου|Οκτωβρίου|Νοεμβρίου|Δεκεμβρίου",
        months_short: "Ιαν|Φεβ|Μαρ|Απρ|Μαϊ|Ιουν|Ιουλ|Αυγ|Σεπ|Οκτ|Νοε|Δεκ",
        days: "Κυριακή|Δευτέρα|Τρίτη|Τετάρτη|Πέμπτη|Παρασκευή|Σάββατο",
        days_short: "Κυρ|Δευ|Τρι|Τετ|Πεμ|Παρ|Σαβ",
        am: "πμ", pm: "μμ",
    }),
    (0x24, language(
        "januar|februar|marec|april|maj|junij|julij|avgust|september|oktober|november|december",
        "jan.|feb.|mar.|apr.|maj|jun.|jul.|avg.|sep.|okt.|nov.|dec.",
        "nedelja|ponedeljek|torek|sreda|četrtek|petek|sobota",
        "ned.|pon.|tor.|sre.|čet.|pet.|sob.",
        "dop.", "pop.",
    )),
    (0x1a, language(
        "siječanj|veljača|ožujak|travanj|svibanj|lipanj|srpanj|kolovoz|rujan|listopad|studeni|prosinac",
        "sij|velj|ožu|tra|svi|lip|srp|kol|ruj|lis|stu|pro",
        "nedjelja|ponedjeljak|utorak|srijeda|četvrtak|petak|subota",
        "ned|pon|uto|sri|čet|pet|sub",
        "AM", "PM",
    )),
    (0x11, language(EAST_ASIAN_MONTHS, EAST_ASIAN_MONTHS, "日曜日|月曜日|火曜日|水曜日|木曜日|金曜日|土曜日", "日|月|火|水|木|金|土", "午前", "午後")),
    (0x04, language(CHINESE_MONTHS, EAST_ASIAN_MONTHS, "星期日|星期一|星期二|星期三|星期四|星期五|星期六", "周日|周一|周二|周三|周四|周五|周六", "上午", "下午")),
    (0x12, language(
        "1월|2월|3월|4월|5월|6월|7월|8월|9월|10월|11월|12월",
        "1월|2월|3월|4월|5월|6월|7월|8월|9월|10월|11월|12월",
        "일요일|월요일|화요일|수요일|목요일|금요일|토요일",
        "일|월|화|수|목|금|토",
        "오전", "오후",
    )),
    (0x01, language(
        "يناير|فبراير|مارس|أبريل|مايو|يونيو|يوليو|أغسطس|سبتمبر|أكتوبر|نوفمبر|ديسمبر",
        "يناير|فبراير|مارس|أبريل|مايو|يونيو|يوليو|أغسطس|سبتمبر|أكتوبر|نوفمبر|ديسمبر",
        "الأحد|الإثنين|الثلاثاء|الأربعاء|الخميس|الجمعة|السبت",
        "الأحد|الإثنين|الثلاثاء|الأربعاء|الخميس|الجمعة|السبت",
        "ص", "م",
    )),
    (0x0d, language(
        "ינואר|פברואר|מרץ|אפריל|מאי|יוני|יולי|אוגוסט|ספטמבר|אוקטובר|נובמבר|דצמבר",
        "ינו|פבר|מרץ|אפר|מאי|יונ|יול|אוג|ספט|אוק|נוב|דצמ",
        "יום ראשון|יום שני|יום שלישי|יום רביעי|יום חמישי|יום שישי|שבת",
        "יום א|יום ב|יום ג|יום ד|יום ה|יום ו|שבת",
        "AM", "PM",
    )),
    (0x1e, language(
        "มกราคม|กุมภาพันธ์|มีนาคม|เมษายน|พฤษภาคม|มิถุนายน|กรกฎาคม|สิงหาคม|กันยายน|ตุลาคม|พฤศจิกายน|ธันวาคม",
        "ม.ค.|ก.พ.|มี.ค.|เม.ย.|พ.ค.|มิ.ย.|ก.ค.|ส.ค.|ก.ย.|ต.ค.|พ.ย.|ธ.ค.",
        "อาทิตย์|จันทร์|อังคาร|พุธ|พฤหัสบดี|ศุกร์|เสาร์",
        "อา.|จ.|อ.|พ.|พฤ.|ศ.|ส.",
        "AM", "PM",
    )),
    (0x2a, language(
        "Tháng Giêng|Tháng Hai|Tháng Ba|Tháng Tư|Tháng Năm|Tháng Sáu|Tháng Bảy|Tháng Tám|Tháng Chín|Tháng Mười|Tháng Mười Một|Tháng Mười Hai",
        "Thg1|Thg2|Thg3|Thg4|Thg5|Thg6|Thg7|Thg8|Thg9|Thg10|Thg11|Thg12",
        "Chủ Nhật|Thứ Hai|Thứ Ba|Thứ Tư|Thứ Năm|Thứ Sáu|Thứ Bảy",
        "CN|T2|T3|T4|T5|T6|T7",
        "SA", "CH",
    )),
    (0x21, language(
        "Januari|Februari|Maret|April|Mei|Juni|Juli|Agustus|September|Oktober|November|Desember",
        "Jan|Feb|Mar|Apr|Mei|Jun|Jul|Agu|Sep|Okt|Nov|Des",
        "Minggu|Senin|Selasa|Rabu|Kamis|Jumat|Sabtu",
        "Min|Sen|Sel|Rab|Kam|Jum|Sab",
        "AM", "PM",
    )),
];

/// The names for a Windows language number; English when the language is not known.
pub fn names(language: u16) -> &'static Names {
    LANGUAGES.iter().find(|(id, _)| *id == language & 0x3ff).map_or(&ENGLISH, |(_, names)| names)
}

/// The names of the Japanese era of a serial day (`g`, `gg`, `ggg`) and the year in it.
pub fn era(day: i64) -> ([&'static str; 3], i64) {
    const ERAS: [(i64, i64, [&str; 3]); 5] = [
        (43_586, 2019, ["R", "令", "令和"]),
        (32_516, 1989, ["H", "平", "平成"]),
        (9_856, 1926, ["S", "昭", "昭和"]),
        (4_595, 1912, ["T", "大", "大正"]),
        (i64::MIN, 1868, ["M", "明", "明治"]),
    ];
    let (_, first, names) = ERAS.iter().find(|(start, ..)| day >= *start).unwrap_or(&ERAS[4]);
    (*names, super::date::civil(day).0 - first + 1)
}

/// A digit in the script that a format code asks for.
pub fn digit(d: u8, numerals: u8) -> char {
    let zero = match numerals {
        0x02 => 0x0660,
        0x03 => 0x06F0,
        0x04 => 0x0966,
        0x05 => 0x09E6,
        0x06 => 0x0A66,
        0x07 => 0x0AE6,
        0x08 => 0x0B66,
        0x09 => 0x0BE6,
        0x0A => 0x0C66,
        0x0B => 0x0CE6,
        0x0C => 0x0D66,
        0x0D => 0x0E50,
        0x0E => 0x0ED0,
        0x0F => 0x0F20,
        0x10 => 0x1040,
        DBNUM3 => 0xFF10,
        DBNUM1 | DBNUM2 => {
            let digits = if numerals == DBNUM1 { "〇一二三四五六七八九" } else { "零壹贰叁肆伍陆柒捌玖" };
            return digits.chars().nth(d as usize).unwrap_or('0');
        }
        _ => 0x30,
    };
    char::from_u32(zero + d as u32).unwrap_or('0')
}
