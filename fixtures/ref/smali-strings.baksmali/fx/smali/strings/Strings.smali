.class public Lfx/smali/strings/Strings;
.super Ljava/lang/Object;
.source "Strings.smali"


# annotations
.annotation runtime Lfx/smali/strings/Tag;
    empty = ""
    mixed = "a\u00e9\u4e2d\ud83d\ude00\u0000z"
    nul = "\u0000"
    pair = "\ud83d\ude00"
.end annotation


# static fields
.field public static final CONTROLS:Ljava/lang/String; = "\t\n\r\u0001\u001f\"\\\u007f"

.field public static final EMPTY:Ljava/lang/String; = ""

.field public static final LONE_HIGH:Ljava/lang/String; = "\ud800"

.field public static final LONE_LOW:Ljava/lang/String; = "\udc00"

.field public static final LONG:Ljava/lang/String; = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

.field public static final NUL:Ljava/lang/String; = "a\u0000b"

.field public static final ONLY_NUL:Ljava/lang/String; = "\u0000"

.field public static final REVERSED_PAIR:Ljava/lang/String; = "\ude00\ud83d"

.field public static final SURROGATES:Ljava/lang/String; = "\ud83d\ude00\udbff\udfff\ud800\udc00"

.field public static final THREE_BYTE:Ljava/lang/String; = "\u0800\u4e2d\u6587\uffff\ufffe"

.field public static final TWO_BYTE:Ljava/lang/String; = "\u00e9\u00f1\u0080\u07ff"

.field public static über:I


# direct methods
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

    const-string v2, "\u00e9\u00f1\u0080\u07ff"

    aput-object v2, v0, v1

    const/4 v1, 0x4

    const-string v2, "\u0800\u4e2d\u6587\uffff\ufffe"

    aput-object v2, v0, v1

    const/4 v1, 0x5

    const-string v2, "\ud83d\ude00\udbff\udfff\ud800\udc00"

    aput-object v2, v0, v1

    const/4 v1, 0x6

    const-string v2, "\ud800"

    aput-object v2, v0, v1

    const/4 v1, 0x7

    const-string v2, "\udc00"

    aput-object v2, v0, v1

    const/16 v1, 0x8

    const-string/jumbo v2, "jumbo \u0000 \ud83d\ude00 \u4e2d"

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

.method public static switchOn(Ljava/lang/String;)I
    .registers 3

    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v0

    sparse-switch v0, :sswitch_data_0

    :cond_0
    const/4 v0, -0x1

    return v0

    :sswitch_0
    const-string v1, ""

    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    const/4 v0, 0x0

    return v0

    :sswitch_1
    const-string v1, "Aa"

    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-nez v1, :cond_1

    const-string v1, "BB"

    invoke-virtual {p0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    const/4 v0, 0x2

    return v0

    :cond_1
    const/4 v0, 0x1

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        0x0 -> :sswitch_0
        0x841 -> :sswitch_1
    .end sparse-switch
.end method

.method public static 日本()I
    .registers 1

    sget v0, Lfx/smali/strings/Strings;->über:I

    return v0
.end method
