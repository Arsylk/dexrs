.class public final Lov/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 11
    return-void
.end method

.method public static appendChar()Ljava/lang/String;
    .registers 2

    .line 178
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 179
    .local v0, "sb":Ljava/lang/StringBuilder;
    const/16 v1, 0x61

    invoke-static {v1}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object v1

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 180
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static builderAsArg(I)Ljava/lang/String;
    .registers 4
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 101
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 102
    .local v0, "inner":Ljava/lang/StringBuilder;
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 103
    const-string v2, "i"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 102
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 105
    .end local v1    # "i":I
    :cond_0
    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "tag:"

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 106
    .local v1, "outer":Ljava/lang/StringBuilder;
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 107
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    return-object v2
.end method

.method public static builderCond(Z)Ljava/lang/String;
    .registers 3
    .param p0, "c"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "c"
        }
    .end annotation

    .line 71
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "a"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 72
    .local v0, "sb":Ljava/lang/StringBuilder;
    if-eqz p0, :cond_0

    .line 73
    const-string v1, "b"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 75
    :cond_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static builderLinear()Ljava/lang/String;
    .registers 2

    .line 87
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "a"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 88
    .local v0, "sb":Ljava/lang/StringBuilder;
    const-string v1, "b"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 89
    const/4 v1, 0x1

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 90
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static builderLoop(I)Ljava/lang/String;
    .registers 4
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 79
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 80
    .local v0, "sb":Ljava/lang/StringBuilder;
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 81
    const-string v2, "x"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 80
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 83
    .end local v1    # "i":I
    :cond_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static builderTwice()Ljava/lang/String;
    .registers 4

    .line 94
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 95
    .local v0, "sb":Ljava/lang/StringBuilder;
    const-string v1, "ab"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 96
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 97
    .local v1, "first":Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    move-result v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    return-object v2
.end method

.method public static bytesRoundTrip()Ljava/lang/String;
    .registers 4

    .line 174
    new-instance v0, Ljava/lang/String;

    const-string v1, "caf\u00e9"

    invoke-virtual {v1}, Ljava/lang/String;->getBytes()[B

    move-result-object v1

    const/4 v2, 0x0

    const/4 v3, 0x5

    invoke-direct {v0, v1, v2, v3}, Ljava/lang/String;-><init>([BII)V

    return-object v0
.end method

.method public static charSequenceLen()I
    .registers 2

    .line 153
    const-string v0, "hello"

    .line 154
    .local v0, "c":Ljava/lang/CharSequence;
    invoke-interface {v0}, Ljava/lang/CharSequence;->length()I

    move-result v1

    return v1
.end method

.method public static clear(Ljava/lang/StringBuilder;)V
    .registers 1
    .param p0, "sb"    # Ljava/lang/StringBuilder;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "sb"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 125
    invoke-static {p0}, Lov/Refl;->clearVia(Ljava/lang/StringBuilder;)V

    .line 126
    return-void
.end method

.method public static emoji()Ljava/lang/String;
    .registers 2

    .line 112
    const-string v0, "\ud83d\ude00C"

    const/4 v1, 0x0

    invoke-static {v0, v1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static hashMod()I
    .registers 1

    .line 24
    const/16 v0, 0x3039

    invoke-static {v0}, Lov/Mix;->hashMod(I)I

    move-result v0

    return v0
.end method

.method public static longLoop()Ljava/lang/String;
    .registers 3

    .line 61
    const-wide/16 v0, 0x5

    const-string v2, "ab"

    invoke-static {v0, v1, v2}, Lov/Mix;->longLoop(JLjava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static longMix()J
    .registers 2

    .line 40
    const-wide/16 v0, 0x2a

    invoke-static {v0, v1}, Lov/Mix;->longMix(J)J

    move-result-wide v0

    return-wide v0
.end method

.method public static negMin()I
    .registers 1

    .line 36
    const/high16 v0, -0x80000000

    invoke-static {v0}, Lov/Mix;->negMin(I)I

    move-result v0

    return v0
.end method

.method public static overflow()I
    .registers 1

    .line 28
    const v0, 0x7fffffff

    invoke-static {v0}, Lov/Mix;->overflowBranch(I)I

    move-result v0

    return v0
.end method

.method public static regexBomb()Z
    .registers 2

    .line 166
    const-string v0, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!"

    const-string v1, "(a+)+$"

    invoke-virtual {v0, v1}, Ljava/lang/String;->matches(Ljava/lang/String;)Z

    move-result v0

    return v0
.end method

.method public static regexOk()Z
    .registers 2

    .line 162
    const-string v0, "aaaa"

    const-string v1, "a+"

    invoke-virtual {v0, v1}, Ljava/lang/String;->matches(Ljava/lang/String;)Z

    move-result v0

    return v0
.end method

.method public static requireStatement()V
    .registers 2

    .line 158
    const-string v0, "x"

    const-string v1, "never null"

    invoke-static {v0, v1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;

    .line 159
    return-void
.end method

.method public static rot()Ljava/lang/String;
    .registers 2

    .line 116
    const-string v0, "\u0012\u001f\u0016\u0016\u0015"

    const/16 v1, 0x7a

    invoke-static {v0, v1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static seededRandom()I
    .registers 3

    .line 138
    new-instance v0, Ljava/util/Random;

    const-wide/16 v1, 0x2a

    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V

    .line 139
    .local v0, "r":Ljava/util/Random;
    const/16 v1, 0x3e8

    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I

    move-result v1

    return v1
.end method

.method public static sha256Head()Ljava/lang/String;
    .registers 5

    .line 144
    :try_start_0
    const-string v0, "SHA-256"

    invoke-static {v0}, Ljava/security/MessageDigest;->getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;

    move-result-object v0

    .line 145
    .local v0, "md":Ljava/security/MessageDigest;
    const-string v1, "abc"

    sget-object v2, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-virtual {v1, v2}, Ljava/lang/String;->getBytes(Ljava/nio/charset/Charset;)[B

    move-result-object v1

    invoke-virtual {v0, v1}, Ljava/security/MessageDigest;->digest([B)[B

    move-result-object v1

    .line 146
    .local v1, "d":[B
    const/4 v2, 0x0

    aget-byte v2, v1, v2

    and-int/lit16 v2, v2, 0xff

    invoke-static {v2}, Ljava/lang/Integer;->toHexString(I)Ljava/lang/String;

    move-result-object v2

    const/4 v3, 0x1

    aget-byte v3, v1, v3

    and-int/lit16 v3, v3, 0xff

    invoke-static {v3}, Ljava/lang/Integer;->toHexString(I)Ljava/lang/String;

    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_0

    return-object v2

    .line 147
    .end local v0    # "md":Ljava/security/MessageDigest;
    .end local v1    # "d":[B
    :catch_0
    move-exception v0

    .line 148
    .local v0, "e":Ljava/lang/Exception;
    const/4 v1, 0x0

    return-object v1
.end method

.method public static shift33()I
    .registers 2

    .line 32
    const/4 v0, 0x1

    const/16 v1, 0x21

    invoke-static {v0, v1}, Lov/Mix;->shiftMask(II)I

    move-result v0

    return v0
.end method

.method public static sparse()Ljava/lang/String;
    .registers 4

    .line 57
    const/16 v0, 0x1388

    invoke-static {v0}, Lov/Mix;->sparse(I)Ljava/lang/String;

    move-result-object v0

    const/4 v1, -0x3

    invoke-static {v1}, Lov/Mix;->sparse(I)Ljava/lang/String;

    move-result-object v1

    const/4 v2, 0x1

    invoke-static {v2}, Lov/Mix;->sparse(I)Ljava/lang/String;

    move-result-object v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v3, "/"

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static sw1()Ljava/lang/String;
    .registers 1

    .line 45
    const/4 v0, 0x1

    invoke-static {v0}, Lov/Mix;->sw(I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static sw7()Ljava/lang/String;
    .registers 1

    .line 49
    const/4 v0, 0x7

    invoke-static {v0}, Lov/Mix;->sw(I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static swDefault()Ljava/lang/String;
    .registers 1

    .line 53
    const/4 v0, 0x3

    invoke-static {v0}, Lov/Mix;->sw(I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static tableViaCall()I
    .registers 1

    .line 66
    invoke-static {}, Lov/Tables;->viaCall()I

    move-result v0

    return v0
.end method

.method public static trimmed()Ljava/lang/String;
    .registers 1

    .line 121
    const-string v0, "  padded  "

    invoke-static {v0}, Lov/Refl;->trimVia(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static unbox(Ljava/lang/String;)I
    .registers 2
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 129
    invoke-static {p0}, Lov/Refl;->unbox(Ljava/lang/String;)I

    move-result v0

    return v0
.end method

.method public static unboxBool(Ljava/lang/String;)Z
    .registers 2
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 133
    invoke-static {p0}, Lov/Refl;->unboxBool(Ljava/lang/String;)Z

    move-result v0

    return v0
.end method

.method public static upper()Ljava/lang/String;
    .registers 1

    .line 170
    const-string v0, "title"

    invoke-virtual {v0}, Ljava/lang/String;->toUpperCase()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static viaBase(Lov/Base;)I
    .registers 2
    .param p0, "b"    # Lov/Base;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "b"
        }
    .end annotation

    .line 15
    invoke-virtual {p0}, Lov/Base;->code()I

    move-result v0

    return v0
.end method

.method public static viaFinal(Lov/FinalBase;)I
    .registers 2
    .param p0, "f"    # Lov/FinalBase;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "f"
        }
    .end annotation

    .line 19
    invoke-virtual {p0}, Lov/FinalBase;->code()I

    move-result v0

    return v0
.end method
