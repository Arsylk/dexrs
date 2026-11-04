.class public final Lfx/kotlin/control/ControlKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/control/ControlKt$WhenMappings;
    }
.end annotation

.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nControl.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Control.kt\nfx/kotlin/control/ControlKt\n+ 2 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n*L\n1#1,177:1\n2208#2,3:178\n*S KotlinDebug\n*F\n+ 1 Control.kt\nfx/kotlin/control/ControlKt\n*L\n97#1:178,3\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000R\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000b\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u000c\n\u0002\u0008\u0004\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0000\n\u0002\u0008\u0005\n\u0002\u0010 \n\u0000\n\u0002\u0010\u0015\n\u0000\n\u0002\u0010$\n\u0002\u0008\u0003\n\u0002\u0010\u0011\n\u0002\u0008\t\n\u0002\u0010\u0002\u001a\u000e\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0004\u001a\u00020\u00052\u0006\u0010\u0006\u001a\u00020\u0007\u001a\u000e\u0010\u0008\u001a\u00020\u00032\u0006\u0010\t\u001a\u00020\u0001\u001a\u0016\u0010\n\u001a\u00020\u000b2\u0006\u0010\u000c\u001a\u00020\u00032\u0006\u0010\r\u001a\u00020\u0005\u001a\u000e\u0010\u000e\u001a\u00020\u00032\u0006\u0010\u000f\u001a\u00020\u0010\u001a\u0010\u0010\u0011\u001a\u00020\u00012\u0008\u0010\u0002\u001a\u0004\u0018\u00010\u0012\u001a\u000e\u0010\u0013\u001a\u00020\u00032\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0014\u001a\u00020\u00032\u0006\u0010\u0015\u001a\u00020\u0003\u001a0\u0010\u0016\u001a\u00020\u00032\u000c\u0010\u0017\u001a\u0008\u0012\u0004\u0012\u00020\u00010\u00182\u0006\u0010\u0019\u001a\u00020\u001a2\u0012\u0010\u001b\u001a\u000e\u0012\u0004\u0012\u00020\u0001\u0012\u0004\u0012\u00020\u00030\u001c\u001a\u000e\u0010\u001d\u001a\u00020\u00032\u0006\u0010\u0015\u001a\u00020\u0003\u001a\u0019\u0010\u001e\u001a\u00020\u00032\u000c\u0010\u001f\u001a\u0008\u0012\u0004\u0012\u00020\u001a0 \u00a2\u0006\u0002\u0010!\u001a\u0016\u0010\"\u001a\u00020\u00032\u0006\u0010\u0017\u001a\u00020\u001a2\u0006\u0010#\u001a\u00020\u0003\u001a\u000e\u0010$\u001a\u00020\u00032\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010%\u001a\u00020\u00032\u0006\u0010&\u001a\u00020\u0001\u001a\u0016\u0010\'\u001a\u00020\u00032\u000e\u0010\u0017\u001a\n\u0012\u0006\u0012\u0004\u0018\u00010\u00010\u0018\u001a\u0006\u0010(\u001a\u00020\u0001\u001a\u0006\u0010)\u001a\u00020*"
    }
    d2 = {
        "classify",
        "",
        "x",
        "",
        "isWeekend",
        "",
        "d",
        "Lfx/kotlin/control/Day;",
        "colour",
        "name",
        "grade",
        "",
        "score",
        "bonus",
        "eval",
        "e",
        "Lfx/kotlin/control/Expr;",
        "describe",
        "",
        "statement",
        "ranges",
        "n",
        "collections",
        "xs",
        "",
        "arr",
        "",
        "m",
        "",
        "whileLoops",
        "labeled",
        "grid",
        "",
        "([[I)I",
        "search",
        "target",
        "sign",
        "parse",
        "s",
        "firstLength",
        "useAll",
        "main",
        ""
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final classify(I)Ljava/lang/String;
    .registers 3

    if-nez p0, :cond_0

    .line 14
    const-string p0, "zero"

    return-object p0

    :cond_0
    const/4 v0, 0x1

    if-eq p0, v0, :cond_4

    const/4 v0, 0x2

    if-eq p0, v0, :cond_4

    const/4 v0, 0x3

    if-eq p0, v0, :cond_4

    const/4 v0, 0x4

    const/16 v1, 0xa

    if-gt v0, p0, :cond_1

    if-ge p0, v1, :cond_1

    .line 16
    const-string p0, "several"

    return-object p0

    :cond_1
    if-gt v1, p0, :cond_2

    const/16 v0, 0x64

    if-ge p0, v0, :cond_2

    .line 17
    const-string p0, "many"

    return-object p0

    :cond_2
    if-ltz p0, :cond_3

    const/16 v0, 0x3e9

    if-ge p0, v0, :cond_3

    .line 19
    const-string p0, "lots"

    return-object p0

    .line 18
    :cond_3
    const-string p0, "out of range"

    return-object p0

    .line 15
    :cond_4
    const-string p0, "few"

    return-object p0
.end method

.method public static final collections(Ljava/util/List;[ILjava/util/Map;)I
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;[I",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 92
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z

    move-result v3

    if-eqz v3, :cond_0

    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/String;

    invoke-virtual {v3}, Ljava/lang/String;->length()I

    move-result v3

    add-int/2addr v2, v3

    goto :goto_0

    .line 93
    :cond_0
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v0

    move v3, v1

    :goto_1
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z

    move-result v4

    if-eqz v4, :cond_1

    add-int/lit8 v4, v3, 0x1

    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Ljava/lang/String;

    invoke-virtual {v5}, Ljava/lang/String;->length()I

    move-result v5

    mul-int/2addr v5, v3

    add-int/2addr v2, v5

    move v3, v4

    goto :goto_1

    .line 94
    :cond_1
    invoke-interface {p0}, Ljava/util/Collection;->size()I

    move-result v0

    move v3, v1

    :goto_2
    if-ge v3, v0, :cond_2

    add-int/2addr v2, v3

    add-int/lit8 v3, v3, 0x1

    goto :goto_2

    .line 95
    :cond_2
    array-length v0, p1

    move v3, v1

    :goto_3
    if-ge v3, v0, :cond_3

    aget v4, p1, v3

    add-int/2addr v2, v4

    add-int/lit8 v3, v3, 0x1

    goto :goto_3

    .line 96
    :cond_3
    invoke-interface {p2}, Ljava/util/Map;->entrySet()Ljava/util/Set;

    move-result-object p1

    invoke-interface {p1}, Ljava/util/Set;->iterator()Ljava/util/Iterator;

    move-result-object p1

    :goto_4
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    move-result p2

    if-eqz p2, :cond_4

    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object p2

    check-cast p2, Ljava/util/Map$Entry;

    invoke-interface {p2}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    invoke-interface {p2}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;

    move-result-object p2

    check-cast p2, Ljava/lang/Number;

    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    move-result p2

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    add-int/2addr v0, p2

    add-int/2addr v2, v0

    goto :goto_4

    .line 179
    :cond_4
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    :goto_5
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result p1

    if-eqz p1, :cond_6

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object p1

    add-int/lit8 p2, v1, 0x1

    if-gez v1, :cond_5

    invoke-static {}, Lkotlin/collections/CollectionsKt;->throwIndexOverflow()V

    :cond_5
    check-cast p1, Ljava/lang/String;

    .line 97
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    move-result p1

    add-int/2addr p1, v1

    add-int/2addr v2, p1

    move v1, p2

    goto :goto_5

    :cond_6
    return v2
.end method

.method public static final colour(Ljava/lang/String;)I
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 29
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v0

    sparse-switch v0, :sswitch_data_0

    goto :goto_0

    :sswitch_0
    const-string v0, "green"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_1

    const p0, 0xff00

    return p0

    :sswitch_1
    const-string v0, "azure"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-nez p0, :cond_0

    goto :goto_0

    :sswitch_2
    const-string v0, "blue"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_1

    :cond_0
    const/16 p0, 0xff

    return p0

    :sswitch_3
    const-string v0, "red"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-nez p0, :cond_2

    :cond_1
    :goto_0
    const/4 p0, 0x0

    return p0

    :cond_2
    const/high16 p0, 0xff0000

    return p0

    :sswitch_data_0
    .sparse-switch
        0x1b891 -> :sswitch_3
        0x2e305a -> :sswitch_2
        0x590228f -> :sswitch_1
        0x5e0cf03 -> :sswitch_0
    .end sparse-switch
.end method

.method public static final describe(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3

    if-nez p0, :cond_0

    .line 54
    const-string p0, "null"

    return-object p0

    .line 55
    :cond_0
    instance-of v0, p0, Ljava/lang/Integer;

    if-eqz v0, :cond_1

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    add-int/lit8 p0, p0, 0x1

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "int "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 56
    :cond_1
    instance-of v0, p0, Ljava/lang/String;

    if-eqz v0, :cond_2

    check-cast p0, Ljava/lang/String;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "string "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 57
    :cond_2
    instance-of v0, p0, [I

    if-eqz v0, :cond_3

    check-cast p0, [I

    array-length p0, p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "ints "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 58
    :cond_3
    const-string p0, "other"

    return-object p0
.end method

.method public static final eval(Lfx/kotlin/control/Expr;)I
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 46
    instance-of v0, p0, Lfx/kotlin/control/Expr$Num;

    if-eqz v0, :cond_0

    check-cast p0, Lfx/kotlin/control/Expr$Num;

    invoke-virtual {p0}, Lfx/kotlin/control/Expr$Num;->getV()I

    move-result p0

    return p0

    .line 47
    :cond_0
    instance-of v0, p0, Lfx/kotlin/control/Expr$Add;

    if-eqz v0, :cond_1

    check-cast p0, Lfx/kotlin/control/Expr$Add;

    invoke-virtual {p0}, Lfx/kotlin/control/Expr$Add;->getL()Lfx/kotlin/control/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v0

    invoke-virtual {p0}, Lfx/kotlin/control/Expr$Add;->getR()Lfx/kotlin/control/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result p0

    add-int/2addr p0, v0

    return p0

    .line 48
    :cond_1
    instance-of v0, p0, Lfx/kotlin/control/Expr$Neg;

    if-eqz v0, :cond_2

    check-cast p0, Lfx/kotlin/control/Expr$Neg;

    invoke-virtual {p0}, Lfx/kotlin/control/Expr$Neg;->getE()Lfx/kotlin/control/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result p0

    neg-int p0, p0

    return p0

    .line 49
    :cond_2
    sget-object v0, Lfx/kotlin/control/Expr$Zero;->INSTANCE:Lfx/kotlin/control/Expr$Zero;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_3

    const/4 p0, 0x0

    return p0

    .line 45
    :cond_3
    new-instance p0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {p0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw p0
.end method

.method public static final firstLength(Ljava/util/List;)I
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 159
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object p0

    :cond_0
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    if-eqz v0, :cond_0

    .line 160
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    if-lez v0, :cond_0

    return v0

    :cond_1
    const/4 p0, 0x0

    return p0
.end method

.method public static final grade(IZ)C
    .registers 3

    const/16 v0, 0x5a

    if-ge p0, v0, :cond_3

    if-eqz p1, :cond_0

    const/16 p1, 0x55

    if-ge p0, p1, :cond_3

    :cond_0
    const/16 p1, 0x50

    if-lt p0, p1, :cond_1

    const/16 p0, 0x42

    return p0

    :cond_1
    if-ltz p0, :cond_2

    const/16 p0, 0x43

    return p0

    .line 40
    :cond_2
    new-instance p0, Ljava/lang/IllegalArgumentException;

    const-string p1, "negative"

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_3
    const/16 p0, 0x41

    return p0
.end method

.method public static final isWeekend(Lfx/kotlin/control/Day;)Z
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 23
    sget-object v0, Lfx/kotlin/control/ControlKt$WhenMappings;->$EnumSwitchMapping$0:[I

    invoke-virtual {p0}, Ljava/lang/Enum;->ordinal()I

    move-result p0

    aget p0, v0, p0

    packed-switch p0, :pswitch_data_0

    new-instance p0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {p0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw p0

    :pswitch_0
    const/4 p0, 0x0

    return p0

    :pswitch_1
    const/4 p0, 0x1

    return p0

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_1
        :pswitch_1
        :pswitch_0
        :pswitch_0
        :pswitch_0
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public static final labeled([[I)I
    .registers 7

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 119
    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    if-ge v2, v0, :cond_2

    .line 120
    aget-object v3, p0, v2

    array-length v3, v3

    move v4, v1

    :goto_1
    if-ge v4, v3, :cond_1

    .line 121
    aget-object v5, p0, v2

    aget v5, v5, v4

    if-ltz v5, :cond_1

    if-nez v5, :cond_0

    mul-int/lit8 v2, v2, 0xa

    add-int/2addr v2, v4

    return v2

    :cond_0
    add-int/lit8 v4, v4, 0x1

    goto :goto_1

    :cond_1
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_2
    const/4 p0, -0x1

    return p0
.end method

.method public static final main()V
    .registers 2

    .line 175
    invoke-static {}, Lfx/kotlin/control/ControlKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/control/ControlKt;->main()V

    return-void
.end method

.method public static final parse(Ljava/lang/String;)I
    .registers 3

    const-string v0, "parsed"

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 150
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result p0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 154
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return p0

    :catchall_0
    move-exception p0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    throw p0

    :catch_0
    sget-object p0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {p0, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    const/4 p0, -0x1

    return p0
.end method

.method public static final ranges(I)I
    .registers 6

    const/4 v0, 0x0

    const/4 v1, 0x1

    move v2, v0

    if-gt v1, p0, :cond_0

    move v3, v1

    :goto_0
    add-int/2addr v2, v3

    if-eq v3, p0, :cond_0

    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    :cond_0
    const/4 v3, -0x2

    .line 81
    invoke-static {p0, v1, v3}, Lkotlin/internal/ProgressionUtilKt;->getProgressionLastElement(III)I

    move-result v3

    if-gt v3, p0, :cond_1

    move v4, p0

    :goto_1
    sub-int/2addr v2, v4

    if-eq v4, v3, :cond_1

    add-int/lit8 v4, v4, -0x2

    goto :goto_1

    :cond_1
    :goto_2
    if-ge v0, p0, :cond_2

    shl-int/lit8 v3, v0, 0x1

    add-int/2addr v2, v3

    add-int/lit8 v0, v0, 0x1

    goto :goto_2

    :cond_2
    if-gt v1, p0, :cond_3

    move v0, p0

    :goto_3
    add-int/lit8 v3, v0, -0x1

    add-int/2addr v2, v0

    if-gt v1, v3, :cond_3

    move v0, v3

    goto :goto_3

    :cond_3
    const/16 v0, 0x61

    :goto_4
    const/16 v3, 0x66

    if-ge v0, v3, :cond_4

    add-int/2addr v2, v0

    add-int/lit8 v0, v0, 0x1

    int-to-char v0, v0

    goto :goto_4

    :cond_4
    :goto_5
    if-ge v1, p0, :cond_5

    sub-int/2addr v2, v1

    add-int/lit8 v1, v1, 0x1

    goto :goto_5

    :cond_5
    return v2
.end method

.method public static final search([II)I
    .registers 5

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    const/4 v0, 0x0

    .line 135
    :goto_0
    array-length v1, p0

    const/4 v2, -0x1

    if-lt v0, v1, :cond_0

    return v2

    .line 136
    :cond_0
    aget v1, p0, v0

    if-ne v1, p1, :cond_1

    return v0

    :cond_1
    if-eq v1, v2, :cond_2

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_2
    const/4 p0, -0x2

    return p0
.end method

.method public static final sign(I)I
    .registers 1

    if-lez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    if-gez p0, :cond_1

    const/4 p0, -0x1

    return p0

    :cond_1
    const/4 p0, 0x0

    return p0
.end method

.method public static final statement(I)I
    .registers 2

    .line 64
    rem-int/lit8 p0, p0, 0x3

    if-eqz p0, :cond_1

    const/4 v0, 0x1

    if-eq p0, v0, :cond_0

    const/4 p0, -0x1

    return p0

    :cond_0
    return v0

    :cond_1
    const/16 p0, 0x14

    return p0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 16

    .line 167
    new-instance v0, Lfx/kotlin/control/Expr$Add;

    new-instance v1, Lfx/kotlin/control/Expr$Num;

    const/4 v2, 0x1

    invoke-direct {v1, v2}, Lfx/kotlin/control/Expr$Num;-><init>(I)V

    new-instance v3, Lfx/kotlin/control/Expr$Neg;

    sget-object v4, Lfx/kotlin/control/Expr$Zero;->INSTANCE:Lfx/kotlin/control/Expr$Zero;

    invoke-direct {v3, v4}, Lfx/kotlin/control/Expr$Neg;-><init>(Lfx/kotlin/control/Expr;)V

    invoke-direct {v0, v1, v3}, Lfx/kotlin/control/Expr$Add;-><init>(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)V

    const/4 v1, 0x5

    .line 168
    invoke-static {v1}, Lfx/kotlin/control/ControlKt;->classify(I)Ljava/lang/String;

    move-result-object v3

    sget-object v4, Lfx/kotlin/control/Day;->SAT:Lfx/kotlin/control/Day;

    invoke-static {v4}, Lfx/kotlin/control/ControlKt;->isWeekend(Lfx/kotlin/control/Day;)Z

    move-result v4

    const-string v5, "blue"

    invoke-static {v5}, Lfx/kotlin/control/ControlKt;->colour(Ljava/lang/String;)I

    move-result v5

    const/16 v6, 0x5b

    const/4 v7, 0x0

    invoke-static {v6, v7}, Lfx/kotlin/control/ControlKt;->grade(IZ)C

    move-result v6

    invoke-static {v0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v0

    filled-new-array {v2}, [I

    move-result-object v8

    invoke-static {v8}, Lfx/kotlin/control/ControlKt;->describe(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v8

    const/4 v9, 0x3

    .line 169
    invoke-static {v9}, Lfx/kotlin/control/ControlKt;->statement(I)I

    move-result v10

    invoke-static {v1}, Lfx/kotlin/control/ControlKt;->ranges(I)I

    move-result v11

    const-string v12, "a"

    invoke-static {v12}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v12

    filled-new-array {v2}, [I

    move-result-object v13

    const-string v14, "k"

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v15

    invoke-static {v14, v15}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v14

    invoke-static {v14}, Lkotlin/collections/MapsKt;->mapOf(Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v14

    invoke-static {v12, v13, v14}, Lfx/kotlin/control/ControlKt;->collections(Ljava/util/List;[ILjava/util/Map;)I

    move-result v12

    invoke-static {v9}, Lfx/kotlin/control/ControlKt;->whileLoops(I)I

    move-result v9

    .line 170
    filled-new-array {v2, v7}, [I

    move-result-object v2

    filled-new-array {v2}, [[I

    move-result-object v2

    invoke-static {v2}, Lfx/kotlin/control/ControlKt;->labeled([[I)I

    move-result v2

    const/4 v7, 0x6

    filled-new-array {v1, v7}, [I

    move-result-object v1

    invoke-static {v1, v7}, Lfx/kotlin/control/ControlKt;->search([II)I

    move-result v1

    const/4 v7, -0x3

    invoke-static {v7}, Lfx/kotlin/control/ControlKt;->sign(I)I

    move-result v7

    const-string v13, "x"

    invoke-static {v13}, Lfx/kotlin/control/ControlKt;->parse(Ljava/lang/String;)I

    move-result v13

    const/4 v14, 0x0

    .line 171
    const-string v15, "ab"

    filled-new-array {v14, v15}, [Ljava/lang/String;

    move-result-object v14

    invoke-static {v14}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v14

    invoke-static {v14}, Lfx/kotlin/control/ControlKt;->firstLength(Ljava/util/List;)I

    move-result v14

    new-instance v15, Ljava/lang/StringBuilder;

    invoke-direct {v15}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v15, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static final whileLoops(I)I
    .registers 3

    const/4 v0, 0x0

    move v1, v0

    :goto_0
    if-ge v0, p0, :cond_0

    add-int/2addr v1, v0

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_0
    add-int/lit8 v1, v1, -0x1

    add-int/lit8 v0, v0, -0x1

    if-gtz v0, :cond_0

    return v1
.end method
