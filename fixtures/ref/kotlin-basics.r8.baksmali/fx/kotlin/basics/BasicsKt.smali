.class public final Lfx/kotlin/basics/BasicsKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nBasics.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Basics.kt\nfx/kotlin/basics/BasicsKt\n+ 2 fake.kt\nkotlin/jvm/internal/FakeKt\n*L\n1#1,97:1\n1#2:98\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0002\u0008\u000f\n\u0002\u0010\u000c\n\u0002\u0008\u0006\n\u0002\u0010\u0000\n\u0002\u0008\u0005\n\u0002\u0010\u0002\n\u0000\u001a\u0016\u0010\r\u001a\u00020\u00052\u0006\u0010\u000e\u001a\u00020\u00052\u0006\u0010\u000f\u001a\u00020\u0005\u001a\u000e\u0010\u0010\u001a\u00020\u00052\u0006\u0010\u0011\u001a\u00020\u0005\u001a\u0010\u0010\u0012\u001a\u00020\u00052\u0008\u0010\u0013\u001a\u0004\u0018\u00010\u0001\u001a\u0017\u0010\u0014\u001a\u0004\u0018\u00010\u00152\u0008\u0010\u0013\u001a\u0004\u0018\u00010\u0001\u00a2\u0006\u0002\u0010\u0016\u001a\u0010\u0010\u0017\u001a\u00020\u00052\u0008\u0010\u0013\u001a\u0004\u0018\u00010\u0001\u001a\u0010\u0010\u0018\u001a\u00020\u00012\u0008\u0010\u0019\u001a\u0004\u0018\u00010\u0001\u001a\u0010\u0010\u001a\u001a\u00020\u00052\u0008\u0010\u0019\u001a\u0004\u0018\u00010\u0001\u001a\u0010\u0010\u001b\u001a\u00020\u00012\u0008\u0010\u0011\u001a\u0004\u0018\u00010\u001c\u001a\u0010\u0010\u001d\u001a\u00020\u00052\u0008\u0010\u0013\u001a\u0004\u0018\u00010\u0001\u001a!\u0010\u001e\u001a\u0004\u0018\u00010\u00052\u0008\u0010\u0011\u001a\u0004\u0018\u00010\u00052\u0008\u0010\u001f\u001a\u0004\u0018\u00010\u0005\u00a2\u0006\u0002\u0010 \u001a\u0006\u0010!\u001a\u00020\"\u001a\u0006\u0010#\u001a\u00020\"\"\u0014\u0010\u0000\u001a\u00020\u0001X\u0086D\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0002\u0010\u0003\"\u001a\u0010\u0004\u001a\u00020\u0005X\u0086\u000e\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007\"\u0004\u0008\u0008\u0010\t\"\u0011\u0010\n\u001a\u00020\u00058F\u00a2\u0006\u0006\u001a\u0004\u0008\u000b\u0010\u0007\"\u000e\u0010\u000c\u001a\u00020\u0005X\u0086T\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "greeting",
        "",
        "getGreeting",
        "()Ljava/lang/String;",
        "counter",
        "",
        "getCounter",
        "()I",
        "setCounter",
        "(I)V",
        "doubled",
        "getDoubled",
        "LIMIT",
        "add",
        "a",
        "b",
        "clampToLimit",
        "x",
        "lengthOrZero",
        "s",
        "firstUpper",
        "",
        "(Ljava/lang/String;)Ljava/lang/Character;",
        "forceLength",
        "requireName",
        "name",
        "nameOrEarly",
        "describe",
        "",
        "scopes",
        "nullableInt",
        "y",
        "(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;",
        "bump",
        "",
        "main"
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

.field private static counter:I = 0x0

.field private static final greeting:Ljava/lang/String; = "hello"


# direct methods
.method public static final add(II)I
    .registers 2

    add-int/2addr p0, p1

    return p0
.end method

.method public static final bump()V
    .registers 1

    .line 85
    sget v0, Lfx/kotlin/basics/BasicsKt;->counter:I

    add-int/lit8 v0, v0, 0x1

    sput v0, Lfx/kotlin/basics/BasicsKt;->counter:I

    return-void
.end method

.method public static final clampToLimit(I)I
    .registers 2

    const/16 v0, 0xa

    if-le p0, v0, :cond_0

    move p0, v0

    :cond_0
    if-gez p0, :cond_1

    const/4 p0, 0x0

    :cond_1
    return p0
.end method

.method public static final describe(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3

    if-nez p0, :cond_0

    .line 43
    const-string p0, "null"

    return-object p0

    .line 45
    :cond_0
    instance-of v0, p0, Ljava/lang/String;

    if-eqz v0, :cond_1

    .line 46
    check-cast p0, Ljava/lang/String;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "string of "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 48
    :cond_1
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final firstUpper(Ljava/lang/String;)Ljava/lang/Character;
    .registers 1

    if-eqz p0, :cond_0

    .line 27
    invoke-static {p0}, Lkotlin/text/StringsKt;->firstOrNull(Ljava/lang/CharSequence;)Ljava/lang/Character;

    move-result-object p0

    if-eqz p0, :cond_0

    invoke-virtual {p0}, Ljava/lang/Character;->charValue()C

    move-result p0

    invoke-static {p0}, Ljava/lang/Character;->toUpperCase(C)C

    move-result p0

    invoke-static {p0}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object p0

    return-object p0

    :cond_0
    const/4 p0, 0x0

    return-object p0
.end method

.method public static final forceLength(Ljava/lang/String;)I
    .registers 1

    .line 30
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    return p0
.end method

.method public static final getCounter()I
    .registers 1

    .line 5
    sget v0, Lfx/kotlin/basics/BasicsKt;->counter:I

    return v0
.end method

.method public static final getDoubled()I
    .registers 1

    .line 7
    sget v0, Lfx/kotlin/basics/BasicsKt;->counter:I

    shl-int/lit8 v0, v0, 0x1

    return v0
.end method

.method public static final getGreeting()Ljava/lang/String;
    .registers 1

    .line 4
    sget-object v0, Lfx/kotlin/basics/BasicsKt;->greeting:Ljava/lang/String;

    return-object v0
.end method

.method public static final lengthOrZero(Ljava/lang/String;)I
    .registers 1

    if-eqz p0, :cond_0

    .line 24
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static final main()V
    .registers 10

    .line 89
    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->bump()V

    .line 90
    new-instance v0, Lfx/kotlin/basics/Account;

    const-wide/16 v1, 0x64

    const/4 v3, 0x1

    invoke-direct {v0, v3, v1, v2}, Lfx/kotlin/basics/Account;-><init>(IJ)V

    const-wide/16 v1, 0x5

    .line 91
    invoke-virtual {v0, v1, v2}, Lfx/kotlin/basics/Account;->deposit(J)J

    .line 92
    const-string v1, " main "

    invoke-virtual {v0, v1}, Lfx/kotlin/basics/Account;->setLabel(Ljava/lang/String;)V

    .line 93
    sget-object v1, Lfx/kotlin/basics/BasicsKt;->greeting:Ljava/lang/String;

    const/4 v2, 0x2

    invoke-static {v3, v2}, Lfx/kotlin/basics/BasicsKt;->add(II)I

    move-result v2

    const/16 v4, 0x2a

    invoke-static {v4}, Lfx/kotlin/basics/BasicsKt;->clampToLimit(I)I

    move-result v4

    const/4 v5, 0x0

    invoke-static {v5}, Lfx/kotlin/basics/BasicsKt;->lengthOrZero(Ljava/lang/String;)I

    move-result v6

    const-string v7, "x"

    invoke-static {v7}, Lfx/kotlin/basics/BasicsKt;->firstUpper(Ljava/lang/String;)Ljava/lang/Character;

    move-result-object v7

    const-string v8, "y"

    invoke-static {v8}, Lfx/kotlin/basics/BasicsKt;->forceLength(Ljava/lang/String;)I

    move-result v8

    new-instance v9, Ljava/lang/StringBuilder;

    invoke-direct {v9}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v9, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v9, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v9, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v9, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v9, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v9}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    sget-object v2, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v2, v1}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 94
    const-string v1, "n"

    invoke-static {v1}, Lfx/kotlin/basics/BasicsKt;->requireName(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v1

    invoke-static {v5}, Lfx/kotlin/basics/BasicsKt;->nameOrEarly(Ljava/lang/String;)I

    move-result v2

    const/4 v4, 0x3

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    invoke-static {v4}, Lfx/kotlin/basics/BasicsKt;->describe(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v4

    const-string v6, "s"

    invoke-static {v6}, Lfx/kotlin/basics/BasicsKt;->scopes(Ljava/lang/String;)I

    move-result v6

    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    invoke-static {v3, v5}, Lfx/kotlin/basics/BasicsKt;->nullableInt(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;

    move-result-object v3

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    sget-object v2, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v2, v1}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 95
    invoke-virtual {v0}, Lfx/kotlin/basics/Account;->getBalance()J

    move-result-wide v1

    invoke-virtual {v0}, Lfx/kotlin/basics/Account;->getLabel()Ljava/lang/String;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/String;->length()I

    move-result v3

    int-to-long v3, v3

    add-long/2addr v1, v3

    invoke-virtual {v0}, Lfx/kotlin/basics/Account;->isEmpty()Z

    move-result v0

    int-to-long v3, v0

    add-long/2addr v1, v3

    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->getDoubled()I

    move-result v0

    int-to-long v3, v0

    add-long/2addr v1, v3

    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, v1, v2}, Ljava/io/PrintStream;->println(J)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/basics/BasicsKt;->main()V

    return-void
.end method

.method public static final nameOrEarly(Ljava/lang/String;)I
    .registers 1

    if-nez p0, :cond_0

    const/4 p0, -0x1

    return p0

    .line 37
    :cond_0
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    return p0
.end method

.method public static final nullableInt(Ljava/lang/Integer;Ljava/lang/Integer;)Ljava/lang/Integer;
    .registers 2

    if-eqz p0, :cond_0

    if-eqz p1, :cond_0

    .line 61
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

    if-eqz p0, :cond_0

    return-object p0

    .line 33
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    const-string v0, "name"

    invoke-direct {p0, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method

.method public static final scopes(Ljava/lang/String;)I
    .registers 3

    if-eqz p0, :cond_0

    .line 53
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    goto :goto_0

    :cond_0
    const/4 p0, 0x0

    .line 54
    :goto_0
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 55
    const-string v1, "!"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    move-result v1

    add-int/2addr v1, p0

    .line 57
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    move-result p0

    add-int/2addr p0, v1

    return p0
.end method

.method public static final setCounter(I)V
    .registers 1

    .line 5
    sput p0, Lfx/kotlin/basics/BasicsKt;->counter:I

    return-void
.end method
