package elea.android

import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

class StringsTest {
    private fun names(directory: String): Set<String> {
        val file = File("src/main/res/$directory/strings.xml")
        val root =
            DocumentBuilderFactory
                .newInstance()
                .newDocumentBuilder()
                .parse(file)
                .documentElement
        return listOf("string", "plurals", "string-array")
            .flatMap { tag ->
                val nodes = root.getElementsByTagName(tag)
                (0 until nodes.length).map { nodes.item(it) }.filterIsInstance<Element>()
            }.filter { it.getAttribute("translatable") != "false" }
            .map { it.getAttribute("name") }
            .toSet()
    }

    @Test
    fun `every language has every text`() {
        assertEquals(names("values"), names("values-de"))
    }
}
