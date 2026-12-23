package com.flux.music

import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.Player

/**
 * Bildirim, kilit ekranı, araba (Bluetooth) ve klavye/kulaklık ⏭ tuşu oturumdaki bu oynatıcıyı görür.
 * Sıranın sonundayken ExoPlayer "sonraki yok" der ve bu tuşlar kapanır; öneriler açıksa ⏭ açık kalsın
 * ve basınca öneriden sıradaki şarkı gelsin (uygulama içindeki ⏭ ile aynı).
 */
class RadioPlayer(
    player: Player,
    private val canSkip: () -> Boolean,
    private val skip: () -> Unit,
) : ForwardingPlayer(player) {

    private fun withNext(c: Player.Commands): Player.Commands =
        if (canSkip()) c.buildUpon().addAll(Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM).build() else c

    override fun getAvailableCommands(): Player.Commands = withNext(super.getAvailableCommands())

    override fun isCommandAvailable(command: Int): Boolean =
        super.isCommandAvailable(command) ||
            ((command == Player.COMMAND_SEEK_TO_NEXT || command == Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM) && canSkip())

    override fun seekToNext() {
        if (!wrappedPlayer.hasNextMediaItem() && canSkip()) skip() else super.seekToNext()
    }

    override fun seekToNextMediaItem() {
        if (!wrappedPlayer.hasNextMediaItem() && canSkip()) skip() else super.seekToNextMediaItem()
    }

    // Oturum komut değişikliğini dinleyiciden alıyor: ham halinin hemen ardından ⏭'li hali gitsin.
    // Dinleyicinin kendisi olduğu gibi eklenmeli: Kotlin'in "by" ile sarması Java'nın varsayılan
    // metotlarını iletmez; oturum "çalıyor" olaylarını duymaz, servis ön plana geçmez, müzik arka planda kesilir.
    private val fixes = HashMap<Player.Listener, Player.Listener>()

    override fun addListener(listener: Player.Listener) {
        super.addListener(listener)
        val fix = object : Player.Listener {
            override fun onAvailableCommandsChanged(availableCommands: Player.Commands) {
                val c = withNext(availableCommands)
                if (c != availableCommands) listener.onAvailableCommandsChanged(c)
            }
        }
        fixes.put(listener, fix)?.let { super.removeListener(it) }
        super.addListener(fix)
    }

    override fun removeListener(listener: Player.Listener) {
        super.removeListener(listener)
        fixes.remove(listener)?.let { super.removeListener(it) }
    }
}
