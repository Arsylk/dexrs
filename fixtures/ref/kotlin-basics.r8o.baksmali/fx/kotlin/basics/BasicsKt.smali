.class public final Lfx/kotlin/basics/BasicsKt;
.super Ljava/lang/Object;
.source "r8-map-id-df9f8664fcac7b22b657105d5cd063daf6afc3bebbf36c5d33303a864931246a"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0002\u0010\u0008\n\u0002\u0008\u0007\n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u000c\n\u0002\u0008\u0007\n\u0002\u0010\u0000\n\u0002\u0008\u0006\n\u0002\u0010\u0002\n\u0002\u0008\u0010\u001a\u001d\u0010\u0003\u001a\u00020\u00002\u0006\u0010\u0001\u001a\u00020\u00002\u0006\u0010\u0002\u001a\u00020\u0000\u00a2\u0006\u0004\u0008\u0003\u0010\u0004\u001a\u0015\u0010\u0006\u001a\u00020\u00002\u0006\u0010\u0005\u001a\u00020\u0000\u00a2\u0006\u0004\u0008\u0006\u0010\u0007\u001a\u0017\u0010\n\u001a\u00020\u00002\u0008\u0010\t\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\n\u0010\u000b\u001a\u0019\u0010\r\u001a\u0004\u0018\u00010\u000c2\u0008\u0010\t\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\r\u0010\u000e\u001a\u0017\u0010\u000f\u001a\u00020\u00002\u0008\u0010\t\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\u000f\u0010\u000b\u001a\u0017\u0010\u0011\u001a\u00020\u00082\u0008\u0010\u0010\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\u0011\u0010\u0012\u001a\u0017\u0010\u0013\u001a\u00020\u00002\u0008\u0010\u0010\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\u0013\u0010\u000b\u001a\u0017\u0010\u0015\u001a\u00020\u00082\u0008\u0010\u0005\u001a\u0004\u0018\u00010\u0014\u00a2\u0006\u0004\u0008\u0015\u0010\u0016\u001a\u0017\u0010\u0017\u001a\u00020\u00002\u0008\u0010\t\u001a\u0004\u0018\u00010\u0008\u00a2\u0006\u0004\u0008\u0017\u0010\u000b\u001a#\u0010\u0019\u001a\u0004\u0018\u00010\u00002\u0008\u0010\u0005\u001a\u0004\u0018\u00010\u00002\u0008\u0010\u0018\u001a\u0004\u0018\u00010\u0000\u00a2\u0006\u0004\u0008\u0019\u0010\u001a\u001a\r\u0010\u001c\u001a\u00020\u001b\u00a2\u0006\u0004\u0008\u001c\u0010\u001d\u001a\r\u0010\u001e\u001a\u00020\u001b\u00a2\u0006\u0004\u0008\u001e\u0010\u001d\"\"\u0010$\u001a\u00020\u00008\u0006@\u0006X\u0086\u000e\u00a2\u0006\u0012\n\u0004\u0008\u0001\u0010\u001f\u001a\u0004\u0008 \u0010!\"\u0004\u0008\"\u0010#\"\u0014\u0010%\u001a\u00020\u00008\u0006X\u0086T\u00a2\u0006\u0006\n\u0004\u0008%\u0010\u001f\"\u001a\u0010&\u001a\u00020\u00088\u0006X\u0086D\u00a2\u0006\u000c\n\u0004\u0008&\u0010\'\u001a\u0004\u0008(\u0010)\"\u0011\u0010+\u001a\u00020\u00008F\u00a2\u0006\u0006\u001a\u0004\u0008*\u0010!"
    }
    d2 = {
        "",
        "a",
        "b",
        "add",
        "(II)I",
        "x",
        "clampToLimit",
        "(I)I",
        "",
        "s",
        "lengthOrZero",
        "(Ljava/lang/String;)I",
        "",
        "firstUpper",
        "(Ljava/lang/String;)Ljava/lang/Character;",
        "forceLength",
        "name",
        "requireName",
        "(Ljava/lang/String;)Ljava/lang/String;",
        "nameOrEarly",
        "",
        "describe",
        "(Ljava/lang/Object;)Ljava/lang/String;",
        "scopes",
        "y",
        "nullableInt",
        "(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;",
        "",
        "bump",
        "()V",
        "main",
        "I",
        "getCounter",
        "()I",
        "setCounter",
        "(I)V",
        "counter",
        "LIMIT",
        "greeting",
        "Ljava/lang/String;",
        "getGreeting",
        "()Ljava/lang/String;",
        "getDoubled",
        "doubled"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final LIMIT:I = 0xa

.field public static a:I


# direct methods
.method public static final add(II)I
    .registers 2

    .line 1
    add-int/2addr p0, p1

    .line 2
    return p0
.end method

.method public static final bump()V
    .registers 1

    .line 1
    sget v0, Lfx/kotlin/basics/BasicsKt;->a:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    sput v0, Lfx/kotlin/basics/BasicsKt;->a:I

    .line 6
    .line 7
    return-void
.end method

.method public static final clampToLimit(I)I
    .registers 2

    .line 1
    const/16 v0, 0xa

    .line 2
    .line 3
    if-le p0, v0, :cond_0

    .line 4
    .line 5
    move p0, v0

    .line 6
    :cond_0
    if-gez p0, :cond_1

    .line 7
    .line 8
    const/4 p0, 0x0

    .line 9
    :cond_1
    return p0
.end method

.method public static final describe(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3

    .line 1
    if-nez p0, :cond_0

    .line 2
    .line 3
    const-string p0, "null"

    .line 4
    .line 5
    return-object p0

    .line 6
    :cond_0
    instance-of v0, p0, Ljava/lang/String;

    .line 7
    .line 8
    if-eqz v0, :cond_1

    .line 9
    .line 10
    check-cast p0, Ljava/lang/String;

    .line 11
    .line 12
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    .line 13
    .line 14
    .line 15
    move-result p0

    .line 16
    new-instance v0, Ljava/lang/StringBuilder;

    .line 17
    .line 18
    const-string v1, "string of "

    .line 19
    .line 20
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 21
    .line 22
    .line 23
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 24
    .line 25
    .line 26
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 27
    .line 28
    .line 29
    move-result-object p0

    .line 30
    return-object p0

    .line 31
    :cond_1
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 32
    .line 33
    .line 34
    move-result-object p0

    .line 35
    return-object p0
.end method

.method public static final firstUpper(Ljava/lang/String;)Ljava/lang/Character;
    .registers 3

    .line 1
    const/4 v0, 0x0

    .line 2
    if-eqz p0, :cond_1

    .line 3
    .line 4
    invoke-interface {p0}, Ljava/lang/CharSequence;->length()I

    .line 5
    .line 6
    .line 7
    move-result v1

    .line 8
    if-nez v1, :cond_0

    .line 9
    .line 10
    move-object p0, v0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    const/4 v1, 0x0

    .line 13
    invoke-interface {p0, v1}, Ljava/lang/CharSequence;->charAt(I)C

    .line 14
    .line 15
    .line 16
    move-result p0

    .line 17
    invoke-static {p0}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    :goto_0
    if-eqz p0, :cond_1

    .line 22
    .line 23
    invoke-virtual {p0}, Ljava/lang/Character;->charValue()C

    .line 24
    .line 25
    .line 26
    move-result p0

    .line 27
    invoke-static {p0}, Ljava/lang/Character;->toUpperCase(C)C

    .line 28
    .line 29
    .line 30
    move-result p0

    .line 31
    invoke-static {p0}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    .line 32
    .line 33
    .line 34
    move-result-object p0

    .line 35
    return-object p0

    .line 36
    :cond_1
    return-object v0
.end method

.method public static final forceLength(Ljava/lang/String;)I
    .registers 1

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    .line 5
    .line 6
    .line 7
    move-result p0

    .line 8
    return p0
.end method

.method public static final getCounter()I
    .registers 1

    .line 1
    sget v0, Lfx/kotlin/basics/BasicsKt;->a:I

    .line 2
    .line 3
    return v0
.end method

.method public static final getDoubled()I
    .registers 1

    .line 1
    sget v0, Lfx/kotlin/basics/BasicsKt;->a:I

    .line 2
    .line 3
    shl-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    return v0
.end method

.method public static final getGreeting()Ljava/lang/String;
    .registers 1

    .line 1
    const-string v0, "hello"

    .line 2
    .line 3
    return-object v0
.end method

.method public static final lengthOrZero(Ljava/lang/String;)I
    .registers 1

    .line 1
    if-eqz p0, :cond_0

    .line 2
    .line 3
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0

    .line 8
    :cond_0
    const/4 p0, 0x0

    .line 9
    return p0
.end method

.method public static final main()V
    .registers 13

    .line 1
    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->bump()V

    const-wide/16 v0, 0x64

    const-wide/16 v2, 0x5

    add-long/2addr v0, v2

    const/4 v2, 0x0

    const/4 v3, 0x5

    move v4, v2

    move v5, v4

    .line 2
    :goto_0
    const-string v6, " main "

    const/4 v7, 0x1

    if-gt v4, v3, :cond_4

    if-nez v5, :cond_0

    move v8, v4

    goto :goto_1

    :cond_0
    move v8, v3

    .line 3
    :goto_1
    invoke-virtual {v6, v8}, Ljava/lang/String;->charAt(I)C

    move-result v8

    .line 4
    invoke-static {v8}, Ljava/lang/Character;->isWhitespace(C)Z

    move-result v9

    if-nez v9, :cond_1

    invoke-static {v8}, Ljava/lang/Character;->isSpaceChar(C)Z

    move-result v8

    if-nez v8, :cond_1

    move v8, v2

    goto :goto_2

    :cond_1
    move v8, v7

    :goto_2
    if-nez v5, :cond_3

    if-nez v8, :cond_2

    move v5, v7

    goto :goto_0

    :cond_2
    add-int/lit8 v4, v4, 0x1

    goto :goto_0

    :cond_3
    if-eqz v8, :cond_4

    add-int/lit8 v3, v3, -0x1

    goto :goto_0

    :cond_4
    add-int/2addr v3, v7

    .line 5
    invoke-virtual {v6, v4, v3}, Ljava/lang/String;->subSequence(II)Ljava/lang/CharSequence;

    move-result-object v3

    .line 6
    invoke-virtual {v3}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object v3

    const/4 v4, 0x2

    .line 7
    invoke-static {v7, v4}, Lfx/kotlin/basics/BasicsKt;->add(II)I

    move-result v4

    const/16 v5, 0x2a

    invoke-static {v5}, Lfx/kotlin/basics/BasicsKt;->clampToLimit(I)I

    move-result v5

    const/4 v6, 0x0

    invoke-static {v6}, Lfx/kotlin/basics/BasicsKt;->lengthOrZero(Ljava/lang/String;)I

    move-result v8

    const-string v9, "x"

    invoke-static {v9}, Lfx/kotlin/basics/BasicsKt;->firstUpper(Ljava/lang/String;)Ljava/lang/Character;

    move-result-object v9

    const-string v10, "y"

    invoke-static {v10}, Lfx/kotlin/basics/BasicsKt;->forceLength(Ljava/lang/String;)I

    move-result v10

    new-instance v11, Ljava/lang/StringBuilder;

    const-string v12, "hello"

    invoke-direct {v11, v12}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    sget-object v5, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v5, v4}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 8
    const-string v4, "n"

    invoke-static {v4}, Lfx/kotlin/basics/BasicsKt;->requireName(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v4

    invoke-static {v6}, Lfx/kotlin/basics/BasicsKt;->nameOrEarly(Ljava/lang/String;)I

    move-result v5

    const/4 v8, 0x3

    invoke-static {v8}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v8

    invoke-static {v8}, Lfx/kotlin/basics/BasicsKt;->describe(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v8

    const-string v9, "s"

    invoke-static {v9}, Lfx/kotlin/basics/BasicsKt;->scopes(Ljava/lang/String;)I

    move-result v9

    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    invoke-static {v10, v6}, Lfx/kotlin/basics/BasicsKt;->nullableInt(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;

    move-result-object v6

    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v10, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    sget-object v5, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v5, v4}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 9
    sget-object v4, Ljava/util/Locale;->ROOT:Ljava/util/Locale;

    invoke-virtual {v3, v4}, Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 10
    invoke-virtual {v3}, Ljava/lang/String;->length()I

    move-result v3

    int-to-long v3, v3

    add-long/2addr v3, v0

    const-wide/16 v5, 0x0

    cmp-long v0, v0, v5

    if-nez v0, :cond_5

    move v2, v7

    :cond_5
    int-to-long v0, v2

    add-long/2addr v3, v0

    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->getDoubled()I

    move-result v0

    int-to-long v0, v0

    add-long/2addr v3, v0

    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, v3, v4}, Ljava/io/PrintStream;->println(J)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    .line 11
    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->main()V

    return-void
.end method

.method public static final nameOrEarly(Ljava/lang/String;)I
    .registers 1

    .line 1
    if-nez p0, :cond_0

    .line 2
    .line 3
    const/4 p0, -0x1

    .line 4
    return p0

    .line 5
    :cond_0
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    .line 6
    .line 7
    .line 8
    move-result p0

    .line 9
    return p0
.end method

.method public static final nullableInt(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;
    .registers 2

    if-eqz p0, :cond_0

    if-eqz p1, :cond_0

    .line 1
    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    add-int/2addr p1, p0

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :cond_0
    const/4 p0, 0x0

    return-object p0
.end method

.method public static final requireName(Ljava/lang/String;)Ljava/lang/String;
    .registers 2

    .line 1
    if-eqz p0, :cond_0

    .line 2
    .line 3
    return-object p0

    .line 4
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 5
    .line 6
    const-string v0, "name"

    .line 7
    .line 8
    invoke-direct {p0, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 9
    .line 10
    .line 11
    throw p0
.end method

.method public static final scopes(Ljava/lang/String;)I
    .registers 3

    .line 1
    if-eqz p0, :cond_0

    .line 2
    .line 3
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    goto :goto_0

    .line 8
    :cond_0
    const/4 p0, 0x0

    .line 9
    :goto_0
    new-instance v0, Ljava/lang/StringBuilder;

    .line 10
    .line 11
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 12
    .line 13
    .line 14
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 15
    .line 16
    .line 17
    const-string v1, "!"

    .line 18
    .line 19
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 20
    .line 21
    .line 22
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    .line 23
    .line 24
    .line 25
    move-result v1

    .line 26
    add-int/2addr v1, p0

    .line 27
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    .line 28
    .line 29
    .line 30
    move-result p0

    .line 31
    add-int/2addr p0, v1

    .line 32
    return p0
.end method

.method public static final setCounter(I)V
    .registers 1

    .line 1
    sput p0, Lfx/kotlin/basics/BasicsKt;->a:I

    .line 2
    .line 3
    return-void
.end method
