# MUTF-8 edge cases: the empty string, an embedded NUL (encoded as C0 80), two- and
# three-byte sequences, surrogate pairs (each half a three-byte sequence), lone surrogates,
# the highest code unit, long strings, and the same strings as field values and annotation
# elements so they also appear in encoded_value form.
.class public Lfx/smali/strings/Strings;
.super Ljava/lang/Object;
.source "Strings.smali"

.annotation runtime Lfx/smali/strings/Tag;
    empty = ""
    nul = "\u0000"
    pair = "😀"
    mixed = "aé中😀\u0000z"
.end annotation

.field public static final EMPTY:Ljava/lang/String; = ""
.field public static final NUL:Ljava/lang/String; = "a\u0000b"
.field public static final ONLY_NUL:Ljava/lang/String; = "\u0000"
.field public static final TWO_BYTE:Ljava/lang/String; = "éñ\u0080߿"
.field public static final THREE_BYTE:Ljava/lang/String; = "ࠀ中文￿￾"
.field public static final SURROGATES:Ljava/lang/String; = "😀􏿿𐀀"
.field public static final LONE_HIGH:Ljava/lang/String; = "\ud800"
.field public static final LONE_LOW:Ljava/lang/String; = "\udc00"
.field public static final REVERSED_PAIR:Ljava/lang/String; = "\ude00\ud83d"
.field public static final CONTROLS:Ljava/lang/String; = "\t\n\r\u0001\u001f\"\\\u007f"
.field public static final LONG:Ljava/lang/String; = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

# const-string and const-string/jumbo with each kind of content
.method public static all()[Ljava/lang/String;
    .registers 16
    const/16 v0, 0xe
    new-array v0, v0, [Ljava/lang/String;
    const/4 v1, 0x0
    const-string v2, ""
    aput-object v2, v0, v1
    const/4 v1, 0x1
    const-string v2, "a\u0000b"
    aput-object v2, v0, v1
    const/4 v1, 0x2
    const-string v2, "\u0000"
    aput-object v2, v0, v1
    const/4 v1, 0x3
    const-string v2, "éñ\u0080߿"
    aput-object v2, v0, v1
    const/4 v1, 0x4
    const-string v2, "ࠀ中文￿￾"
    aput-object v2, v0, v1
    const/4 v1, 0x5
    const-string v2, "😀􏿿𐀀"
    aput-object v2, v0, v1
    const/4 v1, 0x6
    const-string v2, "\ud800"
    aput-object v2, v0, v1
    const/4 v1, 0x7
    const-string v2, "\udc00"
    aput-object v2, v0, v1
    const/16 v1, 0x8
    const-string/jumbo v2, "jumbo \u0000 😀 中"
    aput-object v2, v0, v1
    const/16 v1, 0x9
    const-string v2, "\t\n\r\u0001\u001f\"\\\u007f"
    aput-object v2, v0, v1
    const/16 v1, 0xa
    const-string v2, "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    aput-object v2, v0, v1
    const/16 v1, 0xb
    const-string v2, " "
    aput-object v2, v0, v1
    const/16 v1, 0xc
    const-string v2, "\ude00\ud83d"
    aput-object v2, v0, v1
    const/16 v1, 0xd
    const-string v2, "\u0000\u0000\u0000"
    aput-object v2, v0, v1
    return-object v0
.end method

# strings as member names: a method and a field named with non-ASCII identifiers
.field public static über:I

.method public static 日本()I
    .registers 1
    sget v0, Lfx/smali/strings/Strings;->über:I
    return v0
.end method

# a string switch written by hand: hash codes of "Aa" and "BB" collide
.method public static switchOn(Ljava/lang/String;)I
    .registers 3
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v0
    sparse-switch v0, :hashes
    :miss
    const/4 v0, -0x1
    return v0
    :h_empty
    const-string v1, ""
    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :miss
    const/4 v0, 0x0
    return v0
    :h_aa
    const-string v1, "Aa"
    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-nez v1, :is_aa
    const-string v1, "BB"
    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :miss
    const/4 v0, 0x2
    return v0
    :is_aa
    const/4 v0, 0x1
    return v0
    :hashes
    .sparse-switch
        0x0 -> :h_empty
        0x841 -> :h_aa
    .end sparse-switch
.end method
