package elea.android.ui.photos.text

import org.junit.Assert.assertEquals
import org.junit.Test

class TextLinkTest {
    private fun linked(line: String): List<Pair<String, String>> {
        val words = line.split(' ')
        return linksIn(words).map { (range, address) -> words.slice(range).joinToString(" ") to address }
    }

    @Test
    fun `finds pages`() {
        mapOf(
            "Mehr unter www.example.de." to ("www.example.de." to "https://www.example.de/"),
            "http://example.com/a?b=1" to ("http://example.com/a?b=1" to "http://example.com/a?b=1"),
            "HTTPS://Example.com" to ("HTTPS://Example.com" to "https://example.com/"),
            "(baeckerei-meier.de/brot)" to ("(baeckerei-meier.de/brot)" to "https://baeckerei-meier.de/brot"),
            "WWW.BÄCKER.DE" to ("WWW.BÄCKER.DE" to "https://www.xn--bcker-gra.de/"),
        ).forEach { (line, link) -> assertEquals(line, listOf(link), linked(line)) }
    }

    @Test
    fun `opens nothing but pages`() {
        listOf(
            "Ende.Danach geht es weiter",
            "z.B. am 1.2.2024",
            "https://",
            "javascript:alert(1)",
            "intent://scan/#Intent;end",
            "file:///etc/passwd",
            "content://media/external",
            "bericht.pdf",
        ).forEach { assertEquals(it, emptyList<Any>(), linked(it)) }
    }

    @Test
    fun `an address for e-mail is one, not a page`() =
        assertEquals(
            listOf("info@example.de," to "mailto:info@example.de"),
            linked("E-Mail: info@example.de, sonst nichts"),
        )

    @Test
    fun `dials phone numbers`() {
        mapOf(
            "Tel. 0761 / 123 45 - 0" to ("0761 / 123 45 - 0" to "tel:0761123450"),
            "+49 (0) 761 12345" to ("+49 (0) 761 12345" to "tel:+4976112345"),
            "(0761) 12345" to ("(0761) 12345" to "tel:076112345"),
            "Tel: 076112345" to ("076112345" to "tel:076112345"),
            "Call (555) 123-4567 now" to ("(555) 123-4567" to "tel:5551234567"),
            "555-123-4567" to ("555-123-4567" to "tel:5551234567"),
            "Tel. 0043 1 234567" to ("0043 1 234567" to "tel:00431234567"),
        ).forEach { (line, link) -> assertEquals(line, listOf(link), linked(line)) }
    }

    @Test
    fun `dials no other number`() {
        listOf(
            "Datum 01.02.2024 07:30",
            "01/02/2024",
            "08-12-24",
            "0,99 EUR",
            "Bon 00123456789",
            "Bon 0012 3456 789",
            "Artikel 0761123456",
            "IBAN DE02 1203 0000 0000 2020 51",
            "IBAN DE02120300000000202051",
            "+49",
            "USt-ID DE0123456789",
        ).forEach { assertEquals(it, emptyList<Any>(), linked(it)) }
    }

    @Test
    fun `finds several in the order of the line`() =
        assertEquals(
            listOf("tel:+4976112345", "mailto:info@example.de", "https://example.de/"),
            linked("+49 761 12345 info@example.de example.de").map { it.second },
        )

    @Test
    fun `there are none without words`() = assertEquals(emptyList<TextLink>(), linksIn(emptyList()))
}
