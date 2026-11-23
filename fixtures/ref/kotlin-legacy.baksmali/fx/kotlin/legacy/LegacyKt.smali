.class public final Lfx/kotlin/legacy/LegacyKt;
.super Ljava/lang/Object;
.source "Legacy.kt"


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
    .registers 18
    .param p0, "k"    # I

    .line 34
    move/from16 v0, p0

    sget-object v1, Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;

    check-cast v1, Lkotlin/jvm/functions/Function1;

    .line 35
    .local v1, "square":Lkotlin/jvm/functions/Function1;
    new-instance v2, Lfx/kotlin/legacy/LegacyKt$lambdas$addK$1;

    invoke-direct {v2, v0}, Lfx/kotlin/legacy/LegacyKt$lambdas$addK$1;-><init>(I)V

    check-cast v2, Lkotlin/jvm/functions/Function1;

    .line 36
    .local v2, "addK":Lkotlin/jvm/functions/Function1;
    new-instance v3, Lkotlin/jvm/internal/Ref$IntRef;

    invoke-direct {v3}, Lkotlin/jvm/internal/Ref$IntRef;-><init>()V

    .line 37
    .local v3, "counter":Lkotlin/jvm/internal/Ref$IntRef;
    new-instance v4, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;

    invoke-direct {v4, v3, v0}, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;-><init>(Lkotlin/jvm/internal/Ref$IntRef;I)V

    check-cast v4, Lkotlin/jvm/functions/Function0;

    .line 38
    .local v4, "bump":Lkotlin/jvm/functions/Function0;
    invoke-interface {v4}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    .line 39
    invoke-interface {v4}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    .line 40
    const/4 v5, 0x3

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-interface {v1, v5}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v6

    const/4 v7, 0x4

    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v7

    invoke-interface {v2, v7}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    iget v8, v3, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    const/4 v9, 0x1

    invoke-static {v9}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v9

    const/4 v10, 0x2

    invoke-static {v10}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    filled-new-array {v9, v10, v5}, [Ljava/lang/Integer;

    move-result-object v5

    invoke-static {v5}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v5

    check-cast v5, Ljava/lang/Iterable;

    .local v5, "$this$map$iv":Ljava/lang/Iterable;
    const/4 v9, 0x0

    .line 86
    .local v9, "$i$f$map":I
    new-instance v10, Ljava/util/ArrayList;

    const/16 v11, 0xa

    invoke-static {v5, v11}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v11

    invoke-direct {v10, v11}, Ljava/util/ArrayList;-><init>(I)V

    check-cast v10, Ljava/util/Collection;

    .local v10, "destination$iv$iv":Ljava/util/Collection;
    move-object v11, v5

    .local v11, "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    const/4 v12, 0x0

    .line 87
    .local v12, "$i$f$mapTo":I
    invoke-interface {v11}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v13

    :goto_0
    invoke-interface {v13}, Ljava/util/Iterator;->hasNext()Z

    move-result v14

    if-eqz v14, :cond_0

    invoke-interface {v13}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v14

    .line 88
    .local v14, "item$iv$iv":Ljava/lang/Object;
    move-object v15, v14

    check-cast v15, Ljava/lang/Number;

    invoke-virtual {v15}, Ljava/lang/Number;->intValue()I

    move-result v15

    .local v15, "it":I
    const/16 v16, 0x0

    .line 40
    .local v16, "$i$a$-map-LegacyKt$lambdas$1":I
    mul-int/2addr v15, v0

    .end local v15    # "it":I
    .end local v16    # "$i$a$-map-LegacyKt$lambdas$1":I
    invoke-static {v15}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v15

    .line 88
    invoke-interface {v10, v15}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 89
    .end local v14    # "item$iv$iv":Ljava/lang/Object;
    :cond_0
    nop

    .end local v10    # "destination$iv$iv":Ljava/util/Collection;
    .end local v11    # "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    .end local v12    # "$i$f$mapTo":I
    check-cast v10, Ljava/util/List;

    .line 86
    nop

    .end local v5    # "$this$map$iv":Ljava/lang/Iterable;
    .end local v9    # "$i$f$map":I
    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    const-string v6, " "

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v5

    .line 40
    return-object v5
.end method

.method public static final locals(I)Ljava/lang/String;
    .registers 15
    .param p0, "n"    # I

    .line 74
    new-instance v0, Lfx/kotlin/legacy/LegacyKt$locals$o$1;

    invoke-direct {v0, p0}, Lfx/kotlin/legacy/LegacyKt$locals$o$1;-><init>(I)V

    .line 77
    .local v0, "o":Lfx/kotlin/legacy/LegacyKt$locals$o$1;
    const/16 v1, 0xa

    invoke-static {p0, v1}, Lfx/kotlin/legacy/LegacyKt;->locals$go(II)I

    move-result v1

    const/4 v2, 0x1

    invoke-virtual {v0, v2}, Lfx/kotlin/legacy/LegacyKt$locals$o$1;->compareTo(I)I

    move-result v3

    invoke-static {}, Lfx/kotlin/legacy/Mode;->getEntries()Lkotlin/enums/EnumEntries;

    move-result-object v4

    move-object v5, v4

    check-cast v5, Ljava/lang/Iterable;

    sget-object v4, Lfx/kotlin/legacy/LegacyKt$locals$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$locals$1;

    move-object v11, v4

    check-cast v11, Lkotlin/jvm/functions/Function1;

    const/16 v12, 0x1f

    const/4 v13, 0x0

    const/4 v6, 0x0

    const/4 v7, 0x0

    const/4 v8, 0x0

    const/4 v9, 0x0

    const/4 v10, 0x0

    invoke-static/range {v5 .. v13}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v4

    new-instance v5, Lfx/kotlin/legacy/Pair2;

    const-string v6, "x"

    invoke-direct {v5, v2, v6}, Lfx/kotlin/legacy/Pair2;-><init>(ILjava/lang/String;)V

    const/4 v2, 0x2

    const/4 v6, 0x0

    invoke-static {v5, v2, v6, v2, v6}, Lfx/kotlin/legacy/Pair2;->copy$default(Lfx/kotlin/legacy/Pair2;ILjava/lang/String;ILjava/lang/Object;)Lfx/kotlin/legacy/Pair2;

    move-result-object v2

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v5, " "

    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method private static final locals$go(II)I
    .registers 3
    .param p0, "$n"    # I
    .param p1, "i"    # I

    .line 73
    if-gtz p1, :cond_0

    const/4 v0, 0x0

    goto :goto_0

    :cond_0
    sub-int v0, p1, p0

    invoke-static {p0, v0}, Lfx/kotlin/legacy/LegacyKt;->locals$go(II)I

    move-result v0

    add-int/2addr v0, p1

    :goto_0
    return v0
.end method

.method public static final main()V
    .registers 2

    .line 83
    invoke-static {}, Lfx/kotlin/legacy/LegacyKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 84
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/legacy/LegacyKt;->main()V

    return-void
.end method

.method public static final references()Ljava/lang/String;
    .registers 19

    .line 63
    sget-object v0, Lfx/kotlin/legacy/LegacyKt$references$top$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$top$1;

    check-cast v0, Lkotlin/reflect/KFunction;

    .line 64
    .local v0, "top":Lkotlin/reflect/KFunction;
    new-instance v1, Lfx/kotlin/legacy/LegacyKt$references$bound$1;

    new-instance v2, Lfx/kotlin/legacy/Scaler;

    const/4 v3, 0x3

    invoke-direct {v2, v3}, Lfx/kotlin/legacy/Scaler;-><init>(I)V

    invoke-direct {v1, v2}, Lfx/kotlin/legacy/LegacyKt$references$bound$1;-><init>(Ljava/lang/Object;)V

    check-cast v1, Lkotlin/reflect/KFunction;

    .line 65
    .local v1, "bound":Lkotlin/reflect/KFunction;
    sget-object v2, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$unbound$1;

    check-cast v2, Lkotlin/reflect/KFunction;

    .line 66
    .local v2, "unbound":Lkotlin/reflect/KFunction;
    sget-object v3, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$ctor$1;

    check-cast v3, Lkotlin/reflect/KFunction;

    .line 67
    .local v3, "ctor":Lkotlin/reflect/KFunction;
    sget-object v4, Lfx/kotlin/legacy/LegacyKt$references$prop$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$prop$1;

    check-cast v4, Lkotlin/reflect/KProperty1;

    .line 68
    .local v4, "prop":Lkotlin/reflect/KProperty1;
    move-object v5, v0

    check-cast v5, Lkotlin/jvm/functions/Function1;

    const/4 v6, 0x4

    invoke-static {v6}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v6

    invoke-interface {v5, v6}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    move-object v7, v1

    check-cast v7, Lkotlin/jvm/functions/Function1;

    invoke-interface {v7, v6}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v6

    move-object v7, v2

    check-cast v7, Lkotlin/jvm/functions/Function2;

    new-instance v8, Lfx/kotlin/legacy/Scaler;

    const/4 v9, 0x5

    invoke-direct {v8, v9}, Lfx/kotlin/legacy/Scaler;-><init>(I)V

    const/4 v9, 0x2

    invoke-static {v9}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v9

    invoke-interface {v7, v8, v9}, Lkotlin/jvm/functions/Function2;->invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    move-object v8, v3

    check-cast v8, Lkotlin/jvm/functions/Function1;

    const/4 v10, 0x7

    invoke-static {v10}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    invoke-interface {v8, v10}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v8

    check-cast v8, Lfx/kotlin/legacy/Scaler;

    invoke-virtual {v8}, Lfx/kotlin/legacy/Scaler;->getF()I

    move-result v8

    new-instance v10, Lfx/kotlin/legacy/Pair2;

    const-string v11, "pb"

    const/4 v12, 0x1

    invoke-direct {v10, v12, v11}, Lfx/kotlin/legacy/Pair2;-><init>(ILjava/lang/String;)V

    invoke-interface {v4, v10}, Lkotlin/reflect/KProperty1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    invoke-static {v12}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v11

    filled-new-array {v11, v9}, [Ljava/lang/Integer;

    move-result-object v9

    invoke-static {v9}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v9

    check-cast v9, Ljava/lang/Iterable;

    .local v9, "$this$map$iv":Ljava/lang/Iterable;
    const/4 v11, 0x0

    .line 90
    .local v11, "$i$f$map":I
    new-instance v12, Ljava/util/ArrayList;

    const/16 v13, 0xa

    invoke-static {v9, v13}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v13

    invoke-direct {v12, v13}, Ljava/util/ArrayList;-><init>(I)V

    check-cast v12, Ljava/util/Collection;

    .local v12, "destination$iv$iv":Ljava/util/Collection;
    move-object v13, v9

    .local v13, "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    const/4 v14, 0x0

    .line 91
    .local v14, "$i$f$mapTo":I
    invoke-interface {v13}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v15

    :goto_0
    invoke-interface {v15}, Ljava/util/Iterator;->hasNext()Z

    move-result v16

    if-eqz v16, :cond_0

    invoke-interface {v15}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v16

    .line 92
    .local v16, "item$iv$iv":Ljava/lang/Object;
    move-object/from16 v17, v16

    check-cast v17, Ljava/lang/Number;

    invoke-virtual/range {v17 .. v17}, Ljava/lang/Number;->intValue()I

    move-result v17

    .local v17, "p0":I
    const/16 v18, 0x0

    .line 68
    .local v18, "$i$a$-map-LegacyKt$references$1":I
    invoke-static/range {v17 .. v17}, Lfx/kotlin/legacy/LegacyKt;->twice(I)I

    move-result v17

    move-object/from16 v18, v0

    .end local v0    # "top":Lkotlin/reflect/KFunction;
    .end local v17    # "p0":I
    .local v18, "top":Lkotlin/reflect/KFunction;
    invoke-static/range {v17 .. v17}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    .line 92
    invoke-interface {v12, v0}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    move-object/from16 v0, v18

    goto :goto_0

    .line 93
    .end local v16    # "item$iv$iv":Ljava/lang/Object;
    .end local v18    # "top":Lkotlin/reflect/KFunction;
    .restart local v0    # "top":Lkotlin/reflect/KFunction;
    :cond_0
    move-object/from16 v18, v0

    .end local v0    # "top":Lkotlin/reflect/KFunction;
    .end local v12    # "destination$iv$iv":Ljava/util/Collection;
    .end local v13    # "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    .end local v14    # "$i$f$mapTo":I
    .restart local v18    # "top":Lkotlin/reflect/KFunction;
    move-object v0, v12

    check-cast v0, Ljava/util/List;

    .line 90
    nop

    .end local v9    # "$this$map$iv":Ljava/lang/Iterable;
    .end local v11    # "$i$f$map":I
    new-instance v9, Ljava/lang/StringBuilder;

    invoke-direct {v9}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v9, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    const-string v9, " "

    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 68
    return-object v0
.end method

.method public static final sams(I)Ljava/lang/String;
    .registers 10
    .param p0, "k"    # I

    .line 45
    sget-object v0, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v1, Lfx/kotlin/legacy/Mode;->ADD:Lfx/kotlin/legacy/Mode;

    sget-object v2, Lfx/kotlin/legacy/LegacyKt$sams$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$1;

    check-cast v2, Lfx/kotlin/legacy/Op;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 46
    sget-object v0, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v1, Lfx/kotlin/legacy/Mode;->MUL:Lfx/kotlin/legacy/Mode;

    new-instance v2, Lfx/kotlin/legacy/LegacyKt$sams$2;

    invoke-direct {v2, p0}, Lfx/kotlin/legacy/LegacyKt$sams$2;-><init>(I)V

    check-cast v2, Lfx/kotlin/legacy/Op;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 47
    sget-object v0, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v1, Lfx/kotlin/legacy/Mode;->SUB:Lfx/kotlin/legacy/Mode;

    sget-object v2, Lfx/kotlin/legacy/LegacyKt$sams$3;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$3;

    check-cast v2, Lfx/kotlin/legacy/Op;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    .line 48
    new-instance v0, Lfx/kotlin/legacy/LegacyKt$sams$r$1;

    invoke-direct {v0, p0}, Lfx/kotlin/legacy/LegacyKt$sams$r$1;-><init>(I)V

    check-cast v0, Ljava/lang/Runnable;

    .line 49
    .local v0, "r":Ljava/lang/Runnable;
    invoke-interface {v0}, Ljava/lang/Runnable;->run()V

    .line 50
    new-instance v1, Lfx/kotlin/legacy/LegacyKt$sams$c$1;

    invoke-direct {v1, p0}, Lfx/kotlin/legacy/LegacyKt$sams$c$1;-><init>(I)V

    check-cast v1, Ljava/util/concurrent/Callable;

    .line 51
    .local v1, "c":Ljava/util/concurrent/Callable;
    const-string v2, "a"

    const-string v3, "bb"

    const-string v4, "ccc"

    filled-new-array {v4, v2, v3}, [Ljava/lang/String;

    move-result-object v2

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v2

    check-cast v2, Ljava/lang/Iterable;

    sget-object v3, Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$sams$sorted$1;

    check-cast v3, Ljava/util/Comparator;

    invoke-static {v2, v3}, Lkotlin/collections/CollectionsKt;->sortedWith(Ljava/lang/Iterable;Ljava/util/Comparator;)Ljava/util/List;

    move-result-object v2

    .line 52
    .local v2, "sorted":Ljava/util/List;
    sget-object v3, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v4, Lfx/kotlin/legacy/Mode;->ADD:Lfx/kotlin/legacy/Mode;

    const/4 v5, 0x2

    const/4 v6, 0x3

    invoke-virtual {v3, v4, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v3

    sget-object v4, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v7, Lfx/kotlin/legacy/Mode;->MUL:Lfx/kotlin/legacy/Mode;

    invoke-virtual {v4, v7, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v4

    sget-object v7, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v8, Lfx/kotlin/legacy/Mode;->SUB:Lfx/kotlin/legacy/Mode;

    invoke-virtual {v7, v8, v5, v6}, Lfx/kotlin/legacy/Store;->run(Lfx/kotlin/legacy/Mode;II)I

    move-result v5

    invoke-interface {v1}, Ljava/util/concurrent/Callable;->call()Ljava/lang/Object;

    move-result-object v6

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    const-string v7, " "

    invoke-virtual {v3, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    return-object v3
.end method

.method public static final symbol(Lfx/kotlin/legacy/Mode;)Ljava/lang/String;
    .registers 3
    .param p0, "m"    # Lfx/kotlin/legacy/Mode;

    const-string v0, "m"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 26
    sget-object v0, Lfx/kotlin/legacy/LegacyKt$WhenMappings;->$EnumSwitchMapping$0:[I

    invoke-virtual {p0}, Lfx/kotlin/legacy/Mode;->ordinal()I

    move-result v1

    aget v0, v0, v1

    packed-switch v0, :pswitch_data_0

    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0

    .line 29
    :pswitch_0
    const-string v0, "-"

    goto :goto_0

    .line 28
    :pswitch_1
    const-string v0, "*"

    goto :goto_0

    .line 27
    :pswitch_2
    const-string v0, "+"

    .line 30
    :goto_0
    return-object v0

    nop

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final twice(I)I
    .registers 2
    .param p0, "x"    # I

    .line 55
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 5

    .line 80
    const/4 v0, 0x3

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

    move-result-object v0

    const-string v4, "\n"

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
