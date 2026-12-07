package app.titaniumworkshop

import android.graphics.Color
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Interfejs jest zawsze jasny, więc ikony paska stanu i nawigacji są
    // ciemne także wtedy, gdy telefon ma ciemny motyw.
    val light = SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
    enableEdgeToEdge(statusBarStyle = light, navigationBarStyle = light)
    super.onCreate(savedInstanceState)
  }
}
