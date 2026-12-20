use super::*;
pub(super) const PEOPLE: [(&str, &str, Color); 5] = [
    ("Mira Lis", "ML", LILAC),
    ("Norbert Rak", "NR", MINT),
    ("Ada Nowak", "AN", rgb(251, 182, 143)),
    ("Emil Polak", "EP", rgb(146, 197, 255)),
    ("Stefan Król", "SK", rgb(243, 163, 209)),
];

struct Message<'a> {
    author: usize,
    time: &'a str,
    body: &'a str,
    likes: Option<&'static str>,
}

// The latest eight messages fit the 800px demo.
const MESSAGES: [Message; 8] = [
    Message {
        author: 0,
        time: "18:32",
        body: "W końcu widać gwiazdy! Kto idzie dziś na nocny spacer?",
        likes: None,
    },
    Message {
        author: 1,
        time: "18:34",
        body: "Ja! Gdzie się spotykamy?",
        likes: None,
    },
    Message {
        author: 0,
        time: "18:35",
        body: "O 20:30 przy zachodniej bramie. Stamtąd pójdziemy na wzgórze obok starego obserwatorium. Po wczorajszym deszczu jest sporo błota, więc załóżcie porządne buty.",
        likes: Some("3"),
    },
    Message {
        author: 2,
        time: "18:36",
        body: "Znajdzie się tam miejsce na statyw?",
        likes: None,
    },
    Message {
        author: 3,
        time: "18:39",
        body: "Jasne! Tuż za sosnami jest płaska skała. Widać z niej całą dolinę.",
        likes: None,
    },
    Message {
        author: 2,
        time: "18:40",
        body: "Super, spróbuję złapać światła miasta na długim czasie naświetlania.",
        likes: None,
    },
    Message {
        author: 4,
        time: "18:42",
        body: "Biorę termos z herbatą imbirową i kilka kubków, więc wystarczy dla wszystkich. Kto może po drodze zabrać z klubu latarki z czerwonym światłem?",
        likes: None,
    },
    Message {
        author: 1,
        time: "18:43",
        body: "Wezmę latarki. Do zobaczenia przy bramie!",
        likes: None,
    },
];

fn history_row(id: usize, older: usize) -> Row {
    const NOTES: [&str; 6] = [
        "Na polanie sucho, widoczność bardzo dobra.",
        "Na ścieżce za mostem leży przewrócone drzewo. Łatwiej przejść drugą stroną strumienia.",
        "Przy schronisku mgła.",
        "Z grani widać dziś nawet światła wsi po drugiej stronie jeziora. Warto zabrać lornetkę.",
        "Wracamy żółtym szlakiem.",
        "W dolinie zrobiło się chłodno, a na szczycie mocno wieje. Schodzimy w stronę parkingu.",
    ];
    let minutes = (18 * 60 + 32 + 1440 - (older - id) * 7 % 1440) % 1440;
    let seed = (id as u32).wrapping_mul(2654435761) as usize;
    Message {
        author: (seed >> 15) % PEOPLE.len(),
        time: &format!("{:02}:{:02}", minutes / 60, minutes % 60),
        body: &format!("Wpis nr {} · {}", id + 1, NOTES[(seed >> 20) % NOTES.len()]),
        likes: if seed % 11 < 2 { Some("2") } else { None },
    }
    .into()
}

impl From<Message<'_>> for Row {
    fn from(m: Message<'_>) -> Self {
        Self {
            remote: None,
            author: m.author,
            time: m.time.into(),
            rich: inline::Rich::parse(m.body),
            body: m.body.into(),
            likes: m.likes.map_or(0, |n| n.parse().unwrap()),
            liked: false,
            reply: None,
            edited: false,
            grouped: false,
        }
    }
}
pub(super) fn messages(channel: usize, rows: usize) -> Vec<Row> {
    if channel == 1 {
        let older = rows.saturating_sub(MESSAGES.len());
        return (0..older)
            .map(|id| history_row(id, older))
            .chain(
                MESSAGES
                    .into_iter()
                    .skip(MESSAGES.len().saturating_sub(rows))
                    .map(Row::from),
            )
            .collect();
    }
    let entries = match channel {
        0 => [
            (0, "Witajcie w klubie! Tu ustalamy plany na cały tydzień."),
            (2, "Kto wpada na spotkanie w sobotę?"),
            (3, "Będę o dziesiątej, przyniosę mapy."),
        ],
        2 => [
            (2, "Macie sposób na ostre zdjęcia gwiazd?"),
            (
                3,
                "Ustaw ostrość ręcznie na najjaśniejszą gwiazdę. Powiększ podgląd.",
            ),
            (2, "Dzięki! Spróbuję dziś na wzgórzu."),
        ],
        _ => [
            (1, "Szukam lekkiego statywu na wyjazd w góry."),
            (0, "Mam do oddania mały statyw. Waży pół kilograma."),
            (1, "Brzmi świetnie! Zabierzesz go na spotkanie?"),
        ],
    };
    entries
        .into_iter()
        .enumerate()
        .map(|(i, (author, body))| Row {
            remote: None,
            author,
            time: format!("17:4{i}"),
            rich: inline::Rich::parse(body),
            body: body.into(),
            likes: 0,
            liked: false,
            reply: None,
            edited: false,
            grouped: false,
        })
        .collect()
}
