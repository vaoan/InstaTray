import java.nio.file.Paths;
import java.util.List;

/** AudioExtract: which ways of writing the sound compete, where the file goes, which one stays. */
public class AudioExtractTest {
    public static void main(String[] args) {
        // compressed sound: only the copy keeps the quality without growing
        T.eq("aacCopied", List.of(new AudioExtract.Candidate("copy", "m4a", List.of("-c:a", "copy"))), AudioExtract.candidates("aac"));
        T.eq("opusOwnFile", "opus", AudioExtract.candidates("OPUS").get(0).extension());
        T.eq("unknownIntoMatroska", "mka", AudioExtract.candidates("dts").get(0).extension());
        T.check("lossyNotLossless", !AudioExtract.lossless("aac") && !AudioExtract.lossless("mp3") && !AudioExtract.lossless("vorbis"), "");

        // sound without loss: every lossless encoder competes
        T.eq("pcmEncoders", List.of("FLAC", "ALAC", "TTA", "WavPack"),
                AudioExtract.candidates("pcm_s16le").stream().map(AudioExtract.Candidate::name).toList());
        T.eq("floatOnlyWavPack", List.of("WavPack"),
                AudioExtract.candidates("pcm_f32le").stream().map(AudioExtract.Candidate::name).toList());
        T.eq("flacAlsoAsItIs", List.of("copy", "FLAC", "ALAC", "TTA", "WavPack"),
                AudioExtract.candidates("flac").stream().map(AudioExtract.Candidate::name).toList());
        T.check("noLossyEncoderEver", AudioExtract.candidates("pcm_s24le").stream().noneMatch(c ->
                c.codecArgs().contains("aac") || c.codecArgs().contains("libopus") || c.codecArgs().contains("libmp3lame")), "");

        T.eq("smallestWins", 2, AudioExtract.smallest(new long[]{900, -1, 400, 400, 0}));
        T.eq("allFailed", -1, AudioExtract.smallest(new long[]{-1, 0}));

        T.eq("target", Paths.get("v", "Mi video [abc].m4a"), AudioExtract.target(Paths.get("v", "Mi video [abc].mp4"), "m4a"));
        T.eq("targetNeverTheVideo", Paths.get("v", "a.audio.ogg"), AudioExtract.target(Paths.get("v", "a.ogg"), "ogg"));
        List<String> cmd = AudioExtract.command("ffmpeg", Paths.get("in.mp4"), AudioExtract.candidates("aac").get(0), Paths.get("out.m4a"));
        T.check("commandFirstAudioOnly", cmd.containsAll(List.of("-map", "0:a:0", "-vn", "-c:a", "copy"))
                && cmd.get(cmd.size() - 1).equals("out.m4a") && cmd.indexOf("-i") < cmd.indexOf("-map"), cmd.toString());
        T.done();
    }
}
