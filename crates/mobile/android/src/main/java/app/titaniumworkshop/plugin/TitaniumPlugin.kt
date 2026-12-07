package app.titaniumworkshop.plugin

import android.app.Activity
import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class KeyArgs {
    lateinit var key: String
}

@InvokeArg
class SaveArgs {
    lateinit var key: String
    lateinit var value: String
}

@InvokeArg
class ImageArgs {
    lateinit var path: String
}

/**
 * Tokeny urządzenia. Klucz AES powstaje w Android Keystore i nie da się go
 * z niego wyjąć. W prywatnych ustawieniach aplikacji leży tylko szyfrogram.
 */
@TauriPlugin
class TitaniumPlugin(private val activity: Activity) : Plugin(activity) {
    private val prefs = activity.getSharedPreferences("titanium_tokens", Context.MODE_PRIVATE)

    @Command
    fun save(invoke: Invoke) = answer(invoke) {
        val args = invoke.parseArgs(SaveArgs::class.java)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val sealed = cipher.iv + cipher.doFinal(args.value.toByteArray(Charsets.UTF_8))
        val ok = prefs.edit().putString(args.key, Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()
        if (!ok) throw IllegalStateException("zapis się nie udał")
        JSObject()
    }

    @Command
    fun load(invoke: Invoke) = answer(invoke) {
        val args = invoke.parseArgs(KeyArgs::class.java)
        val result = JSObject()
        // Bez pola "value" = nie ma takiego wpisu.
        val stored = prefs.getString(args.key, null)
        if (stored != null) {
            val sealed = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, IV_SIZE))
            val plain = cipher.doFinal(sealed, IV_SIZE, sealed.size - IV_SIZE)
            result.put("value", String(plain, Charsets.UTF_8))
        }
        result
    }

    @Command
    fun delete(invoke: Invoke) = answer(invoke) {
        val args = invoke.parseArgs(KeyArgs::class.java)
        if (!prefs.edit().remove(args.key).commit()) throw IllegalStateException("usuwanie się nie udało")
        JSObject()
    }

    /**
     * Tekst ze zdjęcia (kod pudełka). ML Kit z modelem wbudowanym w aplikację,
     * więc działa bez internetu i bez Usług Google Play. Zwraca linie tekstu.
     */
    @Command
    fun recognizeText(invoke: Invoke) {
        val image = try {
            val args = invoke.parseArgs(ImageArgs::class.java)
            // fromFilePath czyta też obrót z EXIF, więc zdjęcie z aparatu nie leży bokiem.
            InputImage.fromFilePath(activity, Uri.fromFile(File(args.path)))
        } catch (e: Exception) {
            invoke.reject("Nie da się odczytać zdjęcia: ${e.message}")
            return
        }
        recognizer.process(image)
            .addOnSuccessListener { text ->
                val lines = JSArray()
                for (block in text.textBlocks) for (line in block.lines) lines.put(line.text)
                invoke.resolve(JSObject().put("lines", lines))
            }
            .addOnFailureListener { e -> invoke.reject("Rozpoznawanie tekstu się nie udało: ${e.message}") }
    }

    // Jeden rozpoznawacz na całe życie aplikacji: wczytanie modeli trwa ponad
    // sekundę, a skaner pudełek woła rozpoznawanie co chwilę.
    private val recognizer by lazy { TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS) }

    private fun answer(invoke: Invoke, body: () -> JSObject) {
        try {
            invoke.resolve(body())
        } catch (e: Exception) {
            // Bez treści tokenu: komunikat opisuje tylko rodzaj błędu.
            invoke.reject(e.javaClass.simpleName + (e.message?.let { ": $it" } ?: ""))
        }
    }

    @Synchronized
    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "titanium-device-tokens"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_SIZE = 12
    }
}
