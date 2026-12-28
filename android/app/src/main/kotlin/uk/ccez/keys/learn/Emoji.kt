package uk.ccez.keys.learn

import android.icu.lang.UCharacter
import android.icu.lang.UProperty
import android.os.Build

/**
 * Emoji by name, for ":pizza" typed in a field (owner, 2026-11-15): the
 * phone's own Unicode names (ICU), so no table to keep. Each emoji shown
 * as an emoji by default; names are words ("slice of pizza").
 */
object Emoji {
    // A whole word can suggest an emoji without ':'. Keep everyday names for
    // the former picker categories, including names ICU spells differently.
    private val aliases = buildMap {
        fun names(face: String, words: String) = words.split(' ').forEach { put(it, face) }
        names("🍕", "pizza pizzas пицца بيتزا 피자 पिज़्ज़ा")
        names("🍔", "burger burgers hamburger")
        names("🍟", "fries frites")
        names("🍣", "sushi sushis")
        names("🍝", "pasta spaghetti pâtes")
        names("🍜", "ramen noodles nouilles")
        names("🌮", "taco tacos")
        names("🥗", "salad salade")
        names("🍰", "cake gâteau gateau")
        names("🍩", "donut doughnut beignet")
        names("🍪", "cookie cookies biscuit")
        names("🍫", "chocolate chocolat")
        names("🍦", "icecream glace")
        names("☕", "coffee café cafe kaffee caffè قهوة 커피")
        names("🍵", "tea thé tee")
        names("🍺", "beer bière bier")
        names("🍷", "wine vin wein")
        names("🥂", "cheers santé prost")
        names("🍎", "apple pomme apfel")
        names("🍓", "strawberry fraise")
        names("🍌", "banana banane")
        names("🥖", "baguette")
        names("🧀", "cheese fromage käse")
        names("🎉", "party congrats congratulations celebrate fête fete fiesta félicitations bravo")
        names("🎂", "birthday anniversaire geburtstag cumpleaños")
        names("🎁", "gift cadeau")
        names("❤️", "heart love coeur cœur amour liebe amor حب")
        names("💔", "heartbreak")
        names("🔥", "fire feu fuego")
        names("✨", "sparkles paillettes")
        names("😂", "lol haha mdr rire")
        names("😊", "smile happy sourire heureux")
        names("😭", "cry crying pleurer")
        names("😢", "sad triste")
        names("😡", "angry colère")
        names("😴", "sleep tired dormir fatigué")
        names("😘", "kiss bisous beso")
        names("👋", "wave salut coucou hola")
        names("🙏", "thanks merci gracias danke")
        names("👍", "thumb thumbs thumbsup pouce pouces")
        names("👏", "clap applaudissements")
        names("🐱", "cat kitten chat chaton gato katze")
        names("🐶", "dog puppy chien chiot perro hund")
        names("🐻", "bear ours")
        names("🐰", "bunny rabbit lapin")
        names("🌹", "rose")
        names("🌸", "flower fleur blume")
        names("☀️", "sun soleil sonne")
        names("🌙", "moon lune luna")
        names("⭐", "star étoile")
        names("🌈", "rainbow arc-en-ciel")
        names("❄️", "snow neige")
        names("⚽", "soccer football foot")
        names("🎮", "game gaming jeu jeux")
        names("🎵", "music musique musik música")
        names("🎬", "movie film cinéma")
        names("📚", "books livres")
        names("✈️", "plane airplane avion")
        names("🚗", "car voiture auto")
        names("🚲", "bike vélo")
        names("🏞️", "park parks parc parcs parque parques")
        names("🏠", "house maison casa haus")
        names("📱", "phone téléphone")
        names("💻", "laptop computer ordinateur")
        names("📷", "camera photo")
        names("💡", "idea idée")
        names("🔑", "key clé")
        names("💰", "money argent")
    }

    private val all by lazy {
        val out = ArrayList<Pair<String, List<String>>>()
        val paint = android.graphics.Paint()
        if (Build.VERSION.SDK_INT >= 28) {
            for (range in listOf(0x2300..0x23FF, 0x2600..0x27BF, 0x2B00..0x2BFF, 0x1F000..0x1FAFF)) {
                for (cp in range) {
                    if (!UCharacter.hasBinaryProperty(cp, UProperty.EMOJI_PRESENTATION)) continue
                    // Skin tones, hair components and regional letters aren't emoji alone.
                    if (UCharacter.hasBinaryProperty(cp, UProperty.EMOJI_MODIFIER) ||
                        cp in 0x1F9B0..0x1F9B3 || cp in 0x1F1E6..0x1F1FF) continue
                    val name = UCharacter.getName(cp)?.lowercase() ?: continue
                    val face = String(Character.toChars(cp))
                    if (paint.hasGlyph(face)) out += face to name.split(' ', '-').filter { it.isNotEmpty() }
                }
            }
        }
        out
    }

    @Volatile private var exact: Map<String, String> = emptyMap()

    /** Build once off the typing thread. Multiword name fragments need an explicit colon. */
    fun prepare() {
        exact = buildMap {
            for ((face, words) in all) words.singleOrNull()?.takeIf { it.length >= 3 }?.let { put(it, face) }
        }
    }

    fun forWord(word: String): String? {
        if (word.length !in 2..32) return null
        val q = word.lowercase()
        return aliases[q] ?: exact[q]
    }

    /** Up to `n` emoji whose name has a word starting with `query` (2 letters or more), best first. */
    fun named(query: String, n: Int = 3): List<String> {
        val q = query.lowercase()
        if (q.length < 2 || !q.all { it.isLetter() }) return emptyList()
        return (listOfNotNull(aliases[q]) + all
            .mapNotNull { (e, words) ->
                val rank = when {
                    words.any { it == q } -> 0
                    words.any { it.startsWith(q) } -> 1
                    else -> return@mapNotNull null
                }
                Triple(e, rank, words.size)
            }
            .sortedWith(compareBy({ it.second }, { it.third }))
            .map { it.first }).distinct().take(n)
    }
}
