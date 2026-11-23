.class public final Lfx/kotlin/legacy/LegacyKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/legacy/LegacyKt$WhenMappings;
    }
.end annotation

.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nLegacy.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Legacy.kt\nfx/kotlin/legacy/LegacyKt\n+ 2 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n*L\n1#1,85:1\n1745#2:86\n1820#2,3:87\n1745#2:90\n1820#2,3:91\n*S KotlinDebug\n*F\n+ 1 Legacy.kt\nfx/kotlin/legacy/LegacyKt\n*L\n40#1:86\n40#1:87,3\n68#1:90\n68#1:91,3\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0010\u0008\n\u0002\u0008\u0008\n\u0002\u0010\u0002\u001a\u000e\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0004\u001a\u00020\u00012\u0006\u0010\u0005\u001a\u00020\u0006\u001a\u000e\u0010\u0007\u001a\u00020\u00012\u0006\u0010\u0005\u001a\u00020\u0006\u001a\u000e\u0010\u0008\u001a\u00020\u00062\u0006\u0010\t\u001a\u00020\u0006\u001a\u0006\u0010\n\u001a\u00020\u0001\u001a\u000e\u0010\u000b\u001a\u00020\u00012\u0006\u0010\u000c\u001a\u00020\u0006\u001a\u0006\u0010\r\u001a\u00020\u0001\u001a\u0006\u0010\u000e\u001a\u00020\u000f"
    }
    d2 = {
        "symbol",
        "",
        "m",
        "Lfx/kotlin/legacy/Mode;",
        "lambdas",
        "k",
        "",
        "sams",
        "twice",
        "x",
        "references",
        "locals",
        "n",
        "useAll",
        "main",
        ""
    }
    k = 0x2
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final lambdas(I)Ljava/lang/String;
    .registers 7

    .line 34
    sget-object v0, Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;

    .line 35
    new-instance v1, Lfx/kotlin/legacy/LegacyKt$lambdas$addK$1;

    invoke-direct {v1, p0}, Lfx/kotlin/legacy/LegacyKt$lambdas$addK$1;-><init>(I)V

    .line 36
    new-instance v2, Lkotlin/jvm/internal/Ref$IntRef;

    invoke-direct {v2}, Lkotlin/jvm/internal/Ref$IntRef;-><init>()V

    .line 37
    new-instance v3, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;

    invoke-direct {v3, v2, p0}, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;-><init>(Lkotlin/jvm/internal/Ref$IntRef;I)V

    .line 38
    invoke-interface {v3}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    .line 39
    invoke-interface {v3}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    const/4 v3, 0x3

    .line 40
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    invoke-interface {v0, v3}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    const/4 v4, 0x4

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    invoke-interface {v1, v4}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    iget v2, v2, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    const/4 v4, 0x1

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    const/4 v5, 0x2

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    filled-new-array {v4, v5, v3}, [Ljava/lang/Integer;

    move-result-object v3

    invoke-static {v3}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v3

    .line 86
    new-instance v4, Ljava/util/ArrayList;

    const/16 v5, 0xa

    invoke-static {v3, v5}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v5

    invoke-direct {v4, v5}, Ljava/util/ArrayList;-><init>(I)V

    .line 87
    invoke-interface {v3}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v3

    :goto_0
    invoke-interface {v3}, Ljava/util/Iterator;->hasNext()Z

    move-result v5

    if-eqz v5, :cond_0

    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    .line 88
    check-cast v5, Ljava/lang/Number;

    invoke-virtual {v5}, Ljava/lang/Number;->intValue()I

    move-result v5

    mul-int/2addr v5, p0

    .line 40
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    .line 88
    invoke-interface {v4, v5}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 86
    :cond_0
    new-instance p0, Ljava/lang/StringBuilder;

    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v0, " "

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final locals(I)Ljava/lang/String;
    .registers 12

    .line 74
    new-instance v0, Lfx/kotlin/legacy/LegacyKt$locals$o$1;

    invoke-direct {v0, p0}, Lfx/kotlin/legacy/LegacyKt$locals$o$1;-><init>(I)V

    const/16 v1, 0xa

    .line 77
    invoke-static {p0, v1}, Lfx/kotlin/legacy/LegacyKt;->locals$go(II)I

    move-result p0

    const/4 v1, 0x1

    invoke-virtual {v0, v1}, Lfx/kotlin/legacy/LegacyKt$locals$o$1;->compareTo(I)I

    move-result v0

    invoke-static {}, Lfx/kotlin/legacy/Mode;->getEntries()Lkotlin/enums/EnumEntries;

    move-result-object v2

    sget-object v8, Lfx/kotlin/legacy/LegacyKt$locals$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$locals$1;

    const/16 v9, 0x1f

    const/4 v10, 0x0

    const/4 v3, 0x0

    const/4 v4, 0x0

    const/4 v5, 0x0

    const/4 v6, 0x0

    const/4 v7, 0x0

    invoke-static/range {v2 .. v10}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v2

    new-instance v3, Lfx/kotlin/legacy/Pair2;

    const-string v4, "x"

    invoke-direct {v3, v1, v4}, Lfx/kotlin/legacy/Pair2;-><init>(ILjava/lang/String;)V

    const/4 v1, 0x2

    const/4 v4, 0x0

    invoke-static {v3, v1, v4, v1, v4}, Lfx/kotlin/legacy/Pair2;->copy$default(Lfx/kotlin/legacy/Pair2;ILjava/lang/String;ILjava/lang/Object;)Lfx/kotlin/legacy/Pair2;

    move-result-object v1

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p0, " "

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method private static final locals$go(II)I
    .registers 3

    if-gtz p1, :cond_0

    const/4 p0, 0x0

    return p0

    :cond_0
    sub-int v0, p1, p0

    .line 73
    invoke-static {p0, v0}, Lfx/kotlin/legacy/LegacyKt;->locals$go(II)I

    move-result p0

    add-int/2addr p1, p0

    return p1
.end method

.method public static final main()V
    .registers 2

    .line 83
    invoke-static {}, Lfx/kotlin/legacy/LegacyKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/legacy/LegacyKt;->main()V

    return-void
.end method

.method public static final references()Ljava/lang/String;
    .registers 9

    .line 63
    sget-object v0, Lfx/kotlin/legacy/LegacyKt$references$top$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$top$1;

    .line 64
    new-instance v1, Lfx/kotlin/legacy/LegacyKt$references$bound$1;

    new-instance v2, Lfx/kotlin/legacy/Scaler;

    const/4 v3, 0x3

    invoke-direct {v2, v3}, Lfx/kotlin/legacy/Scaler;-><init>(I)V

    invoke-direct {v1, v2}, Lfx/kotlin/legacy/LegacyKt$references$bound$1;-><init>(Ljava/lang/Object;)V

    .line 65
    sget-object v2, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$unbound$1;

    .line 66
    sget-object v3, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$ctor$1;

    .line 67
    sget-object v4, Lfx/kotlin/legacy/LegacyKt$references$prop$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$prop$1;

    const/4 v5, 0x4

    .line 68
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-interface {v0, v5}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    invoke-interface {v1, v5}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    new-instance v5, Lfx/kotlin/legacy/Scaler;

    const/4 v6, 0x5

    invoke-direct {v5, v6}, Lfx/kotlin/legacy/Scaler;-><init>(I)V

    const/4 v6, 0x2

    invoke-static {v6}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v6

    invoke-interface {v2, v5, v6}, Lkotlin/jvm/functions/Function2;->invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    const/4 v5, 0x7

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-interface {v3, v5}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Lfx/kotlin/legacy/Scaler;

    invoke-virtual {v3}, Lfx/kotlin/legacy/Scaler;->getF()I

    move-result v3

    new-instance v5, Lfx/kotlin/legacy/Pair2;

    const-string v7, "pb"

    const/4 v8, 0x1

    invoke-direct {v5, v8, v7}, Lfx/kotlin/legacy/Pair2;-><init>(ILjava/lang/String;)V

    invoke-interface {v4, v5}, Lkotlin/reflect/KProperty1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v4

    invoke-static {v8}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    filled-new-array {v5, v6}, [Ljava/lang/Integer;

    move-result-object v5

    invoke-static {v5}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v5

    .line 90
    new-instance v6, Ljava/util/ArrayList;

    const/16 v7, 0xa

    invoke-static {v5, v7}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v7

    invoke-direct {v6, v7}, Ljava/util/ArrayList;-><init>(I)V

    .line 91
    invoke-interface {v5}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v5

    :goto_0
    invoke-interface {v5}, Ljava/util/Iterator;->hasNext()Z

    move-result v7

    if-eqz v7, :cond_0

    invoke-interface {v5}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v7

    .line 92
    check-cast v7, Ljava/lang/Number;

    invoke-virtual {v7}, Ljava/lang/Number;->intValue()I

    move-result v7

    .line 68
    invoke-static {v7}, Lfx/kotlin/legacy/LegacyKt;->twice(I)I

    move-result v7

    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v7

    .line 92
    invoke-interface {v6, v7}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 90
    :cond_0
    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v0, " "

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static final sams(I)Ljava/lang/String;
    .registers 8

    .line 45
    sget-object v0, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v1, Lfx/kotlin/legacy/Mode;->ADD:Lfx/kotlin/legacy/Mode;

    sget-object v2, Lfx/kotlin/legacy/LegacyKt$sams$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$1;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 46
    sget-object v2, Lfx/kotlin/legacy/Mode;->MUL:Lfx/kotlin/legacy/Mode;

    new-instance v3, Lfx/kotlin/legacy/LegacyKt$sams$2;

    invoke-direct {v3, p0}, Lfx/kotlin/legacy/LegacyKt$sams$2;-><init>(I)V

    invoke-virtual {v0, v2, v3}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 47
    sget-object v3, Lfx/kotlin/legacy/Mode;->SUB:Lfx/kotlin/legacy/Mode;

    sget-object v4, Lfx/kotlin/legacy/LegacyKt$sams$3;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$3;

    invoke-virtual {v0, v3, v4}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 48
    new-instance v4, Lfx/kotlin/legacy/LegacyKt$sams$r$1;

    invoke-direct {v4, p0}, Lfx/kotlin/legacy/LegacyKt$sams$r$1;-><init>(I)V

    .line 49
    invoke-interface {v4}, Ljava/lang/Runnable;->run()V

    .line 50
    new-instance v4, Lfx/kotlin/legacy/LegacyKt$sams$c$1;

    invoke-direct {v4, p0}, Lfx/kotlin/legacy/LegacyKt$sams$c$1;-><init>(I)V

    .line 51
    const-string p0, "a"

    const-string v5, "bb"

    const-string v6, "ccc"

    filled-new-array {v6, p0, v5}, [Ljava/lang/String;

    move-result-object p0

    invoke-static {p0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object p0

    sget-object v5, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;

    invoke-static {p0, v5}, Lkotlin/collections/CollectionsKt;->sortedWith(Ljava/lang/Iterable;Ljava/util/Comparator;)Ljava/util/List;

    move-result-object p0

    const/4 v5, 0x2

    const/4 v6, 0x3

    .line 52
    invoke-virtual {v0, v1, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v1

    invoke-virtual {v0, v2, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v2

    invoke-virtual {v0, v3, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v0

    invoke-interface {v4}, Ljava/util/concurrent/Callable;->call()Ljava/lang/Object;

    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v1, " "

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final symbol(Lfx/kotlin/legacy/Mode;)Ljava/lang/String;
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 26
    sget-object v0, Lfx/kotlin/legacy/LegacyKt$WhenMappings;->$EnumSwitchMapping$0:[I

    invoke-virtual {p0}, Ljava/lang/Enum;->ordinal()I

    move-result p0

    aget p0, v0, p0

    const/4 v0, 0x1

    if-eq p0, v0, :cond_2

    const/4 v0, 0x2

    if-eq p0, v0, :cond_1

    const/4 v0, 0x3

    if-ne p0, v0, :cond_0

    .line 29
    const-string p0, "-"

    return-object p0

    .line 26
    :cond_0
    new-instance p0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {p0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw p0

    .line 28
    :cond_1
    const-string p0, "*"

    return-object p0

    .line 27
    :cond_2
    const-string p0, "+"

    return-object p0
.end method

.method public static final twice(I)I
    .registers 1

    shl-int/lit8 p0, p0, 0x1

    return p0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 5

    const/4 v0, 0x3

    .line 80
    invoke-static {v0}, Lfx/kotlin/legacy/LegacyKt;->lambdas(I)Ljava/lang/String;

    move-result-object v0

    const/4 v1, 0x2

    invoke-static {v1}, Lfx/kotlin/legacy/LegacyKt;->sams(I)Ljava/lang/String;

    move-result-object v1

    invoke-static {}, Lfx/kotlin/legacy/LegacyKt;->references()Ljava/lang/String;

    move-result-object v2

    const/4 v3, 0x4

    invoke-static {v3}, Lfx/kotlin/legacy/LegacyKt;->locals(I)Ljava/lang/String;

    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "\n"

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
