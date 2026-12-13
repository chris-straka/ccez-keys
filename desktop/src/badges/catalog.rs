//! Source of the names, explanations and embedded vector art for the Mac.
use super::{Badge, Family};

macro_rules! catalog {
    ($($family:ident { $(($id:literal, $name:literal, $help:literal)),+ $(,)? })+) => {
        pub(super) fn lookup(id: &str) -> Option<&'static Badge> {
            match id {
                $($($id => Some(&Badge {
                    id: $id,
                    name: $name,
                    help: $help,
                    family: Family::$family,
                    svg: include_bytes!(concat!("../../assets/grammar/", $id, ".svg")),
                }),)+)+
                _ => None,
            }
        }
        #[cfg(test)]
        pub(super) const ALL: &[&str] = &[$($($id,)+)+];
    };
}

catalog! {
    Number {
        ("singular", "Singular", "One"),
        ("plural", "Plural", "More than one"),
        ("dual", "Dual", "Exactly two"),
        ("paucal", "Paucal", "A small number, as in Russian два часа"),
        ("collective", "Collective", "A group treated as a unit"),
        ("singulative", "Singulative", "One member of a group"),
        ("counting-form", "Counting form", "Used with numerals"),
        ("singular-only", "Singular only", "Normally has no plural"),
        ("plural-only", "Plural only", "Normally has no singular"),
        ("either", "Singular or plural", "The same form can express either number"),
    }
    Person {
        ("first-person", "First person", "The speaker or a group including the speaker"),
        ("second-person", "Second person", "The addressee"),
        ("third-person", "Third person", "Someone or something else"),
        ("impersonal", "Impersonal", "No specific personal subject"),
        ("inclusive", "Inclusive", "We, including you"),
        ("exclusive", "Exclusive", "We, excluding you"),
    }
    Gender {
        ("masculine", "Masculine", "Masculine agreement"),
        ("feminine", "Feminine", "Feminine agreement, as in die Stadt, eine kleine Stadt"),
        ("neuter", "Neuter", "Neuter agreement, as in das Kind, ein kleines Kind"),
        ("common-gender", "Common gender", "One gender shared by masculine and feminine nouns"),
        ("animate", "Animate", "Grammatically treated as living"),
        ("inanimate", "Inanimate", "Grammatically treated as nonliving"),
        ("masculine-personal", "Masculine personal", "Polish plural agreement for groups including a male person"),
        ("non-masculine-personal", "Non-masculine personal", "Polish plural agreement for groups such as women, dogs or books"),
    }
    Tense {
        ("present", "Present", "Current time or a general statement"),
        ("past", "Past", "General past when no narrower form is given"),
        ("nonpast", "Nonpast", "A form covering present and future"),
        ("future", "Future", "Later time"),
        ("preterite", "Preterite", "Simple past, as in German ich ging"),
        ("imperfect", "Imperfect", "A past form often used for background or habit"),
        ("perfect", "Perfect", "An earlier event related to a reference time, as in Ich habe gegessen."),
        ("pluperfect", "Pluperfect", "Before another past event, as in Ich hatte schon gegessen, als sie kam."),
        ("aorist", "Aorist", "A form that often presents an event as a whole"),
    }
    Aspect {
        ("perfective", "Perfective", "Views an event as a whole"),
        ("imperfective", "Imperfective", "Views an event from within or as repeating"),
        ("progressive", "Progressive", "Action in progress"),
        ("habitual", "Habitual", "Regular occurrence"),
        ("iterative", "Iterative", "Repeated occurrences"),
        ("continuative", "Continuative", "Ongoing or continuing action"),
        ("prospective", "Prospective", "An event about to happen"),
        ("resultative", "Resultative", "State resulting from an action"),
        ("experiential", "Experiential", "Something experienced before"),
    }
    Form {
        ("infinitive", "Infinitive", "A nonfinite form often used in dictionaries"),
        ("participle", "Participle", "Participle of unspecified type"),
        ("past-participle", "Past participle", "A verb form as in German ich bin gegangen"),
        ("present-participle", "Present participle", "The form in French parlant"),
        ("gerund", "Gerund", "A verbal noun or adverbial form depending on the language"),
        ("converb", "Converb", "A verb form linking a dependent event"),
        ("verbal-noun", "Verbal noun", "A noun built from a verb"),
        ("stem", "Stem", "The part an ending attaches to"),
        ("te-form", "Te-form", "Japanese linking form such as 食べて"),
        ("ta-form", "Ta-form", "Japanese plain past, as in 食べた or 読んだ"),
    }
    Mood {
        ("indicative", "Indicative", "A statement, as in Il vient."),
        ("subjunctive", "Subjunctive", "Used in certain dependent clauses, wishes or possibilities"),
        ("conditional", "Conditional", "An action contingent on a condition"),
        ("imperative", "Imperative", "A direct command or request"),
        ("jussive", "Jussive", "An instruction or wish, often for another person"),
        ("optative", "Optative", "A wish"),
        ("hortative", "Hortative", "An invitation to act together"),
        ("potential", "Potential", "Ability or possibility"),
        ("necessitative", "Necessitative", "Need or obligation"),
        ("volitional", "Volitional", "Intention or proposal"),
        ("counterfactual", "Counterfactual", "A situation contrary to fact"),
        ("desiderative", "Desiderative", "Desire to act"),
        ("dubitative", "Dubitative", "Doubt or uncertainty"),
    }
    Voice {
        ("active", "Active", "Ordinary active construction"),
        ("passive", "Passive", "The affected participant is foregrounded"),
        ("middle", "Middle", "The subject participates in or is affected by the event"),
        ("causative", "Causative", "Causing or letting someone act"),
        ("reflexive", "Reflexive", "An action directed back at the subject"),
        ("reciprocal", "Reciprocal", "An action directed at each other, as in Ils se regardent."),
        ("transitive", "Transitive", "Can take a direct object"),
        ("intransitive", "Intransitive", "Used without a direct object"),
    }
    Polarity {
        ("affirmative", "Affirmative", "Positive polarity"),
        ("negative", "Negative", "Negation"),
        ("interrogative", "Interrogative", "A question"),
        ("inferential", "Inferential", "The speaker infers the event"),
        ("reported", "Reported", "Information attributed to someone else"),
        ("presumptive", "Presumptive", "An assumption or conjecture"),
    }
    Case {
        ("nominative", "Nominative", "Often marks the subject"),
        ("accusative", "Accusative", "Often marks the direct object"),
        ("dative", "Dative", "Often marks a recipient"),
        ("genitive", "Genitive", "Possession or another noun relationship"),
        ("instrumental", "Instrumental", "Means or instrument"),
        ("vocative", "Vocative", "Direct address"),
        ("locative", "Locative", "Location"),
        ("prepositional", "Prepositional", "A case used after certain prepositions"),
        ("oblique", "Oblique", "A form used outside the direct case"),
        ("direct", "Direct", "A counterpart of the oblique form"),
        ("ergative", "Ergative", "Marks the agent of a transitive clause in some systems"),
    }
    Spatial {
        ("ablative", "Ablative", "Away from"),
        ("allative", "Allative", "Toward"),
        ("adessive", "Adessive", "At or near"),
        ("inessive", "Inessive", "Inside"),
        ("illative", "Illative", "Into"),
        ("elative", "Elative", "Out of"),
        ("superessive", "Superessive", "On a surface"),
        ("sublative", "Sublative", "Onto"),
        ("delative", "Delative", "Off a surface"),
        ("terminative", "Terminative", "Up to a limit"),
        ("translative", "Translative", "Becoming something"),
        ("causal-final", "Causal-final", "Reason or purpose"),
        ("essive-formal", "Essive-formal", "In the capacity or form of something"),
        ("essive-modal", "Essive-modal", "Manner or state"),
        ("comitative", "Comitative", "In the company of"),
    }
    Possession {
        ("definite", "Definite", "An identified referent"),
        ("indefinite", "Indefinite", "An unspecified referent"),
        ("construct-state", "Construct state", "A noun linked to a following possessor"),
        ("possessive", "Possessive", "Marks possession"),
        ("one-possessed-item", "One possessed item", "One thing owned"),
        ("multiple-possessed-items", "Multiple possessed items", "Several things owned"),
        ("article-attached", "Article attached", "The article is part of the form"),
        ("classifier", "Classifier", "A counting or classification word"),
    }
    Degree {
        ("positive-degree", "Positive degree", "Uncompared form"),
        ("comparative", "Comparative", "Higher or lower degree"),
        ("superlative", "Superlative", "Extreme degree within a group"),
        ("diminutive", "Diminutive", "Smallness or affection"),
        ("augmentative", "Augmentative", "Larger size or intensity"),
        ("attributive", "Attributive", "Modifies a noun directly"),
        ("predicative", "Predicative", "Says something about the subject"),
    }
    Inflection {
        ("strong", "Strong", "Strong inflection class"),
        ("weak", "Weak", "Weak inflection class"),
        ("mixed", "Mixed", "Mixed inflection class"),
        ("short-form", "Short form", "Short inflected form"),
        ("long-form", "Long form", "Long inflected form"),
        ("indeclinable", "Indeclinable", "Does not change for case"),
        ("irregular", "Irregular", "An exception to the regular pattern"),
        ("broken-plural", "Broken plural", "Plural formed by changing the internal pattern"),
        ("sound-plural", "Sound plural", "Plural formed with a regular ending"),
        ("diptote", "Diptote", "Reduced Arabic case ending pattern"),
        ("triptote", "Triptote", "Full Arabic case ending pattern"),
    }
    Register {
        ("plain", "Plain", "Japanese plain style"),
        ("polite", "Polite", "Politeness toward the listener"),
        ("honorific", "Honorific", "Raises the person being discussed"),
        ("humble", "Humble", "Lowers the speaker or their group"),
        ("formal", "Formal", "Formal register"),
        ("informal", "Informal", "Casual register"),
        ("familiar", "Familiar", "Close or familiar address"),
        ("voseo", "Voseo", "Spanish forms for vos"),
        ("tuteo", "Tuteo", "Spanish forms for tú"),
    }
    Pronoun {
        ("personal", "Personal", "Refers to a grammatical person"),
        ("demonstrative", "Demonstrative", "Points to a particular referent"),
        ("relative", "Relative", "Introduces a relative clause"),
        ("proximal", "Proximal", "Near the speaker"),
        ("medial", "Medial", "At intermediate distance or near the listener"),
        ("distal", "Distal", "Further away"),
    }
    Clause {
        ("topic", "Topic", "What the clause is about"),
        ("subject", "Subject", "Grammatical subject marker"),
        ("object", "Object", "Object marker"),
        ("focus", "Focus", "The highlighted constituent"),
        ("contrastive", "Contrastive", "Marks a contrast"),
        ("subordinate", "Subordinate", "A dependent clause"),
        ("sequential", "Sequential", "One event follows another"),
        ("simultaneous", "Simultaneous", "Two events overlap in time"),
    }
}
