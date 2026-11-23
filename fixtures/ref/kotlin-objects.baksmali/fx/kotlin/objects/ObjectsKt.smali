.class public final Lfx/kotlin/objects/ObjectsKt;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nObjects.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Objects.kt\nfx/kotlin/objects/ObjectsKt\n+ 2 fake.kt\nkotlin/jvm/internal/FakeKt\n*L\n1#1,173:1\n1#2:174\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000 \n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0010\u0002\u001a\u000e\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0004\u001a\u00020\u00052\u0006\u0010\u0006\u001a\u00020\u0007\u001a\u0006\u0010\u0008\u001a\u00020\u0001\u001a\u0006\u0010\t\u001a\u00020\n"
    }
    d2 = {
        "describe",
        "",
        "s",
        "Lfx/kotlin/objects/Screen;",
        "weigh",
        "",
        "e",
        "Lfx/kotlin/objects/Event;",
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
.method public static final describe(Lfx/kotlin/objects/Screen;)Ljava/lang/String;
    .registers 5
    .param p0, "s"    # Lfx/kotlin/objects/Screen;

    const-string v0, "s"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 23
    nop

    .line 24
    sget-object v0, Lfx/kotlin/objects/Screen$Loading;->INSTANCE:Lfx/kotlin/objects/Screen$Loading;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const-string v0, "loading"

    goto :goto_0

    .line 25
    :cond_0
    sget-object v0, Lfx/kotlin/objects/Screen$Empty;->INSTANCE:Lfx/kotlin/objects/Screen$Empty;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    const-string v0, "empty"

    goto :goto_0

    .line 26
    :cond_1
    instance-of v0, p0, Lfx/kotlin/objects/Screen$Content;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/objects/Screen$Content;

    invoke-virtual {v0}, Lfx/kotlin/objects/Screen$Content;->getItems()Ljava/util/List;

    move-result-object v0

    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v0

    move-object v1, p0

    check-cast v1, Lfx/kotlin/objects/Screen$Content;

    invoke-virtual {v1}, Lfx/kotlin/objects/Screen$Content;->getPage()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "content "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, " p"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    goto :goto_0

    .line 27
    :cond_2
    instance-of v0, p0, Lfx/kotlin/objects/Screen$Failed;

    if-eqz v0, :cond_4

    move-object v0, p0

    check-cast v0, Lfx/kotlin/objects/Screen$Failed;

    invoke-virtual {v0}, Lfx/kotlin/objects/Screen$Failed;->getCode()I

    move-result v0

    move-object v1, p0

    check-cast v1, Lfx/kotlin/objects/Screen$Failed;

    invoke-virtual {v1}, Lfx/kotlin/objects/Screen$Failed;->getReason()Ljava/lang/String;

    move-result-object v1

    if-nez v1, :cond_3

    const-string v1, "?"

    :cond_3
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "failed "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, " "

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 28
    :goto_0
    return-object v0

    .line 23
    :cond_4
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method

.method public static final main()V
    .registers 2

    .line 171
    invoke-static {}, Lfx/kotlin/objects/ObjectsKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 172
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/objects/ObjectsKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 18

    .line 152
    const/4 v0, 0x4

    new-array v0, v0, [Lfx/kotlin/objects/Screen;

    sget-object v1, Lfx/kotlin/objects/Screen$Loading;->INSTANCE:Lfx/kotlin/objects/Screen$Loading;

    const/4 v2, 0x0

    aput-object v1, v0, v2

    sget-object v1, Lfx/kotlin/objects/Screen$Empty;->INSTANCE:Lfx/kotlin/objects/Screen$Empty;

    const/4 v3, 0x1

    aput-object v1, v0, v3

    new-instance v1, Lfx/kotlin/objects/Screen$Content;

    const-string v4, "b"

    const-string v5, "a"

    filled-new-array {v5, v4}, [Ljava/lang/String;

    move-result-object v4

    invoke-static {v4}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v4

    const/4 v6, 0x2

    const/4 v7, 0x0

    invoke-direct {v1, v4, v2, v6, v7}, Lfx/kotlin/objects/Screen$Content;-><init>(Ljava/util/List;IILkotlin/jvm/internal/DefaultConstructorMarker;)V

    aput-object v1, v0, v6

    new-instance v1, Lfx/kotlin/objects/Screen$Failed;

    const/4 v4, 0x3

    invoke-direct {v1, v4, v7}, Lfx/kotlin/objects/Screen$Failed;-><init>(ILjava/lang/String;)V

    aput-object v1, v0, v4

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    .line 153
    .local v0, "screens":Ljava/util/List;
    move-object v8, v0

    check-cast v8, Ljava/lang/Iterable;

    const-string v1, "|"

    move-object v9, v1

    check-cast v9, Ljava/lang/CharSequence;

    new-instance v14, Lfx/kotlin/objects/ObjectsKt$0;

    invoke-direct {v14}, Lfx/kotlin/objects/ObjectsKt$0;-><init>()V

    const/16 v15, 0x1e

    const/16 v16, 0x0

    const/4 v10, 0x0

    const/4 v11, 0x0

    const/4 v12, 0x0

    const/4 v13, 0x0

    invoke-static/range {v8 .. v16}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v8

    .line 154
    .local v8, "a":Ljava/lang/String;
    move-object v9, v0

    check-cast v9, Ljava/lang/Iterable;

    move-object v10, v1

    check-cast v10, Ljava/lang/CharSequence;

    new-instance v15, Lfx/kotlin/objects/ObjectsKt$1;

    invoke-direct {v15}, Lfx/kotlin/objects/ObjectsKt$1;-><init>()V

    const/16 v16, 0x1e

    const/16 v17, 0x0

    const/4 v12, 0x0

    const/4 v13, 0x0

    const/4 v14, 0x0

    invoke-static/range {v9 .. v17}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v1

    .line 155
    .local v1, "b":Ljava/lang/String;
    new-array v9, v4, [Lfx/kotlin/objects/Event;

    sget-object v10, Lfx/kotlin/objects/Event$Tick;->INSTANCE:Lfx/kotlin/objects/Event$Tick;

    aput-object v10, v9, v2

    new-instance v10, Lfx/kotlin/objects/Event$Key;

    const/16 v11, 0x6b

    invoke-direct {v10, v11, v3}, Lfx/kotlin/objects/Event$Key;-><init>(CZ)V

    aput-object v10, v9, v3

    sget-object v10, Lfx/kotlin/objects/Event$Quit;->INSTANCE:Lfx/kotlin/objects/Event$Quit;

    aput-object v10, v9, v6

    invoke-static {v9}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v9

    .line 156
    .local v9, "events":Ljava/util/List;
    move-object v10, v9

    check-cast v10, Ljava/lang/Iterable;

    invoke-interface {v10}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v10

    move v11, v2

    :goto_0
    invoke-interface {v10}, Ljava/util/Iterator;->hasNext()Z

    move-result v12

    if-eqz v12, :cond_0

    invoke-interface {v10}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v12

    check-cast v12, Lfx/kotlin/objects/Event;

    .line 174
    nop

    .local v12, "it":Lfx/kotlin/objects/Event;
    const/4 v13, 0x0

    .line 156
    .local v13, "$i$a$-sumOfInt-ObjectsKt$useAll$c$1":I
    invoke-static {v12}, Lfx/kotlin/objects/ObjectsKt;->weigh(Lfx/kotlin/objects/Event;)I

    move-result v12

    .end local v12    # "it":Lfx/kotlin/objects/Event;
    .end local v13    # "$i$a$-sumOfInt-ObjectsKt$useAll$c$1":I
    add-int/2addr v11, v12

    goto :goto_0

    .line 157
    .local v11, "c":I
    :cond_0
    sget-object v10, Lfx/kotlin/objects/Idle;->INSTANCE:Lfx/kotlin/objects/Idle;

    sget-object v12, Lfx/kotlin/objects/Idle;->INSTANCE:Lfx/kotlin/objects/Idle;

    sget-object v13, Lfx/kotlin/objects/Idle;->INSTANCE:Lfx/kotlin/objects/Idle;

    invoke-static {v12, v13}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v12

    sget-object v13, Lfx/kotlin/objects/Event$Tick;->INSTANCE:Lfx/kotlin/objects/Event$Tick;

    new-instance v14, Lfx/kotlin/objects/Screen$Content;

    const-string v15, "z"

    invoke-static {v15}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v15

    invoke-direct {v14, v15, v2, v6, v7}, Lfx/kotlin/objects/Screen$Content;-><init>(Ljava/util/List;IILkotlin/jvm/internal/DefaultConstructorMarker;)V

    invoke-static {v14, v7, v6, v3, v7}, Lfx/kotlin/objects/Screen$Content;->copy$default(Lfx/kotlin/objects/Screen$Content;Ljava/util/List;IILjava/lang/Object;)Lfx/kotlin/objects/Screen$Content;

    move-result-object v2

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v7

    const-string v10, " "

    invoke-virtual {v7, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v12}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    .line 158
    .local v2, "d":Ljava/lang/String;
    sget-object v7, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v7}, Lfx/kotlin/objects/Counter$Companion;->reset()V

    .line 159
    sget-object v7, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v7, v4}, Lfx/kotlin/objects/Counter$Companion;->of(I)Lfx/kotlin/objects/Counter;

    move-result-object v7

    .line 160
    .local v7, "counter":Lfx/kotlin/objects/Counter;
    invoke-virtual {v7}, Lfx/kotlin/objects/Counter;->bump()I

    .line 161
    invoke-virtual {v7}, Lfx/kotlin/objects/Counter;->bump()I

    .line 162
    invoke-virtual {v7}, Lfx/kotlin/objects/Counter;->getValue()I

    move-result v12

    sget-object v13, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v13}, Lfx/kotlin/objects/Counter$Companion;->getTotal()I

    move-result v13

    sget-object v14, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v14}, Lfx/kotlin/objects/Counter$Companion;->getDoubled()I

    move-result v14

    sget-object v15, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v15}, Lfx/kotlin/objects/Counter$Companion;->getCreated()Ljava/util/List;

    move-result-object v15

    new-instance v6, Ljava/lang/StringBuilder;

    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v6, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v6

    const-string v12, " 2 counter"

    invoke-virtual {v6, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v6

    .line 163
    .local v6, "e":Ljava/lang/String;
    sget-object v12, Lfx/kotlin/objects/Token;->Maker:Lfx/kotlin/objects/Token$Maker;

    invoke-virtual {v12, v4}, Lfx/kotlin/objects/Token$Maker;->make(I)Lfx/kotlin/objects/Token;

    move-result-object v12

    invoke-virtual {v12}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v12

    sget-object v13, Lfx/kotlin/objects/Token;->EMPTY:Lfx/kotlin/objects/Token;

    invoke-virtual {v13}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v13

    invoke-virtual {v13}, Ljava/lang/String;->length()I

    move-result v13

    sget-object v14, Lfx/kotlin/objects/Token;->Maker:Lfx/kotlin/objects/Token$Maker;

    invoke-virtual {v14, v3}, Lfx/kotlin/objects/Token$Maker;->make(I)Lfx/kotlin/objects/Token;

    move-result-object v3

    invoke-virtual {v3}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v3

    new-instance v14, Ljava/lang/StringBuilder;

    invoke-direct {v14}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v14, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 164
    .local v3, "f":Ljava/lang/String;
    sget-object v12, Lfx/kotlin/objects/Config;->INSTANCE:Lfx/kotlin/objects/Config;

    invoke-virtual {v12, v5}, Lfx/kotlin/objects/Config;->get(Ljava/lang/String;)I

    move-result v5

    sget-object v12, Lfx/kotlin/objects/Config;->INSTANCE:Lfx/kotlin/objects/Config;

    const-string v13, "q"

    invoke-virtual {v12, v13}, Lfx/kotlin/objects/Config;->get(Ljava/lang/String;)I

    move-result v12

    sget-object v13, Lfx/kotlin/objects/Config;->INSTANCE:Lfx/kotlin/objects/Config;

    invoke-virtual {v13}, Lfx/kotlin/objects/Config;->getLoads()I

    move-result v13

    sget-object v14, Lfx/kotlin/objects/Config;->INSTANCE:Lfx/kotlin/objects/Config;

    invoke-virtual {v14}, Lfx/kotlin/objects/Config;->order()Ljava/lang/String;

    move-result-object v14

    new-instance v15, Ljava/lang/StringBuilder;

    invoke-direct {v15}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v15, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v5

    .line 165
    .local v5, "g":Ljava/lang/String;
    sget-object v12, Lfx/kotlin/objects/Registry;->INSTANCE:Lfx/kotlin/objects/Registry;

    const/4 v13, 0x2

    invoke-virtual {v12, v13}, Lfx/kotlin/objects/Registry;->make(I)Ljava/lang/String;

    move-result-object v12

    sget-object v13, Lfx/kotlin/objects/Registry;->INSTANCE:Lfx/kotlin/objects/Registry;

    invoke-virtual {v13, v4}, Lfx/kotlin/objects/Registry;->make(I)Ljava/lang/String;

    move-result-object v4

    invoke-static {}, Lfx/kotlin/objects/Registry;->made()I

    move-result v13

    new-instance v14, Ljava/lang/StringBuilder;

    invoke-direct {v14}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v14, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 166
    .local v4, "h":Ljava/lang/String;
    sget-object v12, Lfx/kotlin/objects/Holder;->Companion:Lfx/kotlin/objects/Holder$Companion;

    invoke-virtual {v12}, Lfx/kotlin/objects/Holder$Companion;->getNames()Ljava/util/List;

    move-result-object v12

    sget-object v13, Lfx/kotlin/objects/Holder;->Companion:Lfx/kotlin/objects/Holder$Companion;

    invoke-virtual {v13}, Lfx/kotlin/objects/Holder$Companion;->getInitialised()Z

    move-result v13

    sget-object v14, Lfx/kotlin/objects/Shape;->Companion:Lfx/kotlin/objects/Shape$Companion;

    const/16 v15, 0xb

    invoke-virtual {v14, v15}, Lfx/kotlin/objects/Shape$Companion;->clamp(I)I

    move-result v14

    new-instance v15, Lfx/kotlin/objects/Square;

    invoke-direct {v15}, Lfx/kotlin/objects/Square;-><init>()V

    invoke-virtual {v15}, Lfx/kotlin/objects/Square;->getSides()I

    move-result v15

    move-object/from16 v16, v0

    .end local v0    # "screens":Ljava/util/List;
    .local v16, "screens":Ljava/util/List;
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v13}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v15}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v10, " 8"

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 167
    .local v0, "i":Ljava/lang/String;
    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v10, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    const-string v12, "\n"

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v10

    return-object v10
.end method

.method static final useAll$lambda$0(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 2
    .param p0, "it"    # Lfx/kotlin/objects/Screen;

    const-string v0, "it"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 153
    invoke-static {p0}, Lfx/kotlin/objects/ObjectsKt;->describe(Lfx/kotlin/objects/Screen;)Ljava/lang/String;

    move-result-object v0

    check-cast v0, Ljava/lang/CharSequence;

    return-object v0
.end method

.method static final useAll$lambda$1(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 2
    .param p0, "it"    # Lfx/kotlin/objects/Screen;

    const-string v0, "it"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 154
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object v0

    check-cast v0, Ljava/lang/CharSequence;

    return-object v0
.end method

.method public static final weigh(Lfx/kotlin/objects/Event;)I
    .registers 2
    .param p0, "e"    # Lfx/kotlin/objects/Event;

    const-string v0, "e"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 30
    nop

    .line 31
    instance-of v0, p0, Lfx/kotlin/objects/Event$Tick;

    if-eqz v0, :cond_0

    invoke-virtual {p0}, Lfx/kotlin/objects/Event;->getWeight()I

    move-result v0

    goto :goto_0

    .line 32
    :cond_0
    instance-of v0, p0, Lfx/kotlin/objects/Event$Key;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/objects/Event$Key;

    invoke-virtual {v0}, Lfx/kotlin/objects/Event$Key;->getShift()Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-virtual {p0}, Lfx/kotlin/objects/Event;->getWeight()I

    move-result v0

    mul-int/lit8 v0, v0, 0x2

    goto :goto_0

    :cond_1
    invoke-virtual {p0}, Lfx/kotlin/objects/Event;->getWeight()I

    move-result v0

    goto :goto_0

    .line 33
    :cond_2
    sget-object v0, Lfx/kotlin/objects/Event$Quit;->INSTANCE:Lfx/kotlin/objects/Event$Quit;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_3

    const/4 v0, -0x1

    .line 34
    :goto_0
    return v0

    .line 30
    :cond_3
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method
