.class public final Lfx/kotlin/objects/ObjectsKt;
.super Ljava/lang/Object;
.source "SourceFile"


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
.method public static synthetic $r8$lambda$75hRXE-ZvGprnl-1V43-GLfpKWQ(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 1

    invoke-static {p0}, Lfx/kotlin/objects/ObjectsKt;->useAll$lambda$0(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$Fq8SyXfEMI1icJOcJ9dJepWTs34(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 1

    invoke-static {p0}, Lfx/kotlin/objects/ObjectsKt;->useAll$lambda$1(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0
.end method

.method public static final describe(Lfx/kotlin/objects/Screen;)Ljava/lang/String;
    .registers 4

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 24
    sget-object v0, Lfx/kotlin/objects/Screen$Loading;->INSTANCE:Lfx/kotlin/objects/Screen$Loading;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const-string p0, "loading"

    return-object p0

    .line 25
    :cond_0
    sget-object v0, Lfx/kotlin/objects/Screen$Empty;->INSTANCE:Lfx/kotlin/objects/Screen$Empty;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    const-string p0, "empty"

    return-object p0

    .line 26
    :cond_1
    instance-of v0, p0, Lfx/kotlin/objects/Screen$Content;

    if-eqz v0, :cond_2

    check-cast p0, Lfx/kotlin/objects/Screen$Content;

    invoke-virtual {p0}, Lfx/kotlin/objects/Screen$Content;->getItems()Ljava/util/List;

    move-result-object v0

    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v0

    invoke-virtual {p0}, Lfx/kotlin/objects/Screen$Content;->getPage()I

    move-result p0

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "content "

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v0, " p"

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 27
    :cond_2
    instance-of v0, p0, Lfx/kotlin/objects/Screen$Failed;

    if-eqz v0, :cond_4

    check-cast p0, Lfx/kotlin/objects/Screen$Failed;

    invoke-virtual {p0}, Lfx/kotlin/objects/Screen$Failed;->getCode()I

    move-result v0

    invoke-virtual {p0}, Lfx/kotlin/objects/Screen$Failed;->getReason()Ljava/lang/String;

    move-result-object p0

    if-nez p0, :cond_3

    const-string p0, "?"

    :cond_3
    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "failed "

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v0, " "

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 23
    :cond_4
    new-instance p0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {p0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw p0
.end method

.method public static final main()V
    .registers 2

    .line 171
    invoke-static {}, Lfx/kotlin/objects/ObjectsKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/objects/ObjectsKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 19

    .line 152
    new-instance v0, Lfx/kotlin/objects/Screen$Content;

    const-string v1, "b"

    const-string v2, "a"

    filled-new-array {v2, v1}, [Ljava/lang/String;

    move-result-object v1

    invoke-static {v1}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v1

    const/4 v3, 0x0

    const/4 v4, 0x2

    const/4 v5, 0x0

    invoke-direct {v0, v1, v3, v4, v5}, Lfx/kotlin/objects/Screen$Content;-><init>(Ljava/util/List;IILkotlin/jvm/internal/DefaultConstructorMarker;)V

    new-instance v1, Lfx/kotlin/objects/Screen$Failed;

    const/4 v6, 0x3

    invoke-direct {v1, v6, v5}, Lfx/kotlin/objects/Screen$Failed;-><init>(ILjava/lang/String;)V

    const/4 v7, 0x4

    new-array v7, v7, [Lfx/kotlin/objects/Screen;

    sget-object v8, Lfx/kotlin/objects/Screen$Loading;->INSTANCE:Lfx/kotlin/objects/Screen$Loading;

    aput-object v8, v7, v3

    sget-object v8, Lfx/kotlin/objects/Screen$Empty;->INSTANCE:Lfx/kotlin/objects/Screen$Empty;

    const/4 v9, 0x1

    aput-object v8, v7, v9

    aput-object v0, v7, v4

    aput-object v1, v7, v6

    invoke-static {v7}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v10

    .line 153
    new-instance v0, Lfx/kotlin/objects/ObjectsKt$0;

    invoke-direct {v0, v3}, Lfx/kotlin/objects/ObjectsKt$0;-><init>(B)V

    const/16 v17, 0x1e

    const/16 v18, 0x0

    const-string v11, "|"

    const/4 v12, 0x0

    const/4 v13, 0x0

    const/4 v14, 0x0

    const/4 v15, 0x0

    move-object/from16 v16, v0

    invoke-static/range {v10 .. v18}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    .line 154
    new-instance v1, Lfx/kotlin/objects/ObjectsKt$0;

    invoke-direct {v1, v9}, Lfx/kotlin/objects/ObjectsKt$0;-><init>(B)V

    const-string v11, "|"

    move-object/from16 v16, v1

    invoke-static/range {v10 .. v18}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v1

    .line 155
    new-instance v7, Lfx/kotlin/objects/Event$Key;

    const/16 v8, 0x6b

    invoke-direct {v7, v8, v9}, Lfx/kotlin/objects/Event$Key;-><init>(CZ)V

    new-array v8, v6, [Lfx/kotlin/objects/Event;

    sget-object v10, Lfx/kotlin/objects/Event$Tick;->INSTANCE:Lfx/kotlin/objects/Event$Tick;

    aput-object v10, v8, v3

    aput-object v7, v8, v9

    sget-object v7, Lfx/kotlin/objects/Event$Quit;->INSTANCE:Lfx/kotlin/objects/Event$Quit;

    aput-object v7, v8, v4

    invoke-static {v8}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v7

    .line 156
    invoke-interface {v7}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v7

    move v8, v3

    :goto_0
    invoke-interface {v7}, Ljava/util/Iterator;->hasNext()Z

    move-result v10

    if-eqz v10, :cond_0

    invoke-interface {v7}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v10

    check-cast v10, Lfx/kotlin/objects/Event;

    invoke-static {v10}, Lfx/kotlin/objects/ObjectsKt;->weigh(Lfx/kotlin/objects/Event;)I

    move-result v10

    add-int/2addr v8, v10

    goto :goto_0

    .line 157
    :cond_0
    sget-object v7, Lfx/kotlin/objects/Idle;->INSTANCE:Lfx/kotlin/objects/Idle;

    invoke-static {v7, v7}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v10

    sget-object v11, Lfx/kotlin/objects/Event$Tick;->INSTANCE:Lfx/kotlin/objects/Event$Tick;

    new-instance v12, Lfx/kotlin/objects/Screen$Content;

    const-string v13, "z"

    invoke-static {v13}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v13

    invoke-direct {v12, v13, v3, v4, v5}, Lfx/kotlin/objects/Screen$Content;-><init>(Ljava/util/List;IILkotlin/jvm/internal/DefaultConstructorMarker;)V

    invoke-static {v12, v5, v4, v9, v5}, Lfx/kotlin/objects/Screen$Content;->copy$default(Lfx/kotlin/objects/Screen$Content;Ljava/util/List;IILjava/lang/Object;)Lfx/kotlin/objects/Screen$Content;

    move-result-object v3

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v7, " "

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 158
    sget-object v5, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v5}, Lfx/kotlin/objects/Counter$Companion;->reset()V

    .line 159
    invoke-virtual {v5, v6}, Lfx/kotlin/objects/Counter$Companion;->of(I)Lfx/kotlin/objects/Counter;

    move-result-object v10

    .line 160
    invoke-virtual {v10}, Lfx/kotlin/objects/Counter;->bump()I

    .line 161
    invoke-virtual {v10}, Lfx/kotlin/objects/Counter;->bump()I

    .line 162
    invoke-virtual {v10}, Lfx/kotlin/objects/Counter;->getValue()I

    move-result v10

    invoke-virtual {v5}, Lfx/kotlin/objects/Counter$Companion;->getTotal()I

    move-result v11

    invoke-virtual {v5}, Lfx/kotlin/objects/Counter$Companion;->getDoubled()I

    move-result v12

    invoke-virtual {v5}, Lfx/kotlin/objects/Counter$Companion;->getCreated()Ljava/util/List;

    move-result-object v5

    new-instance v13, Ljava/lang/StringBuilder;

    invoke-direct {v13}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v13, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v5, " 2 counter"

    invoke-virtual {v13, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v5

    .line 163
    sget-object v10, Lfx/kotlin/objects/Token;->Maker:Lfx/kotlin/objects/Token$Maker;

    invoke-virtual {v10, v6}, Lfx/kotlin/objects/Token$Maker;->make(I)Lfx/kotlin/objects/Token;

    move-result-object v11

    invoke-virtual {v11}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v11

    sget-object v12, Lfx/kotlin/objects/Token;->EMPTY:Lfx/kotlin/objects/Token;

    invoke-virtual {v12}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v12

    invoke-virtual {v12}, Ljava/lang/String;->length()I

    move-result v12

    invoke-virtual {v10, v9}, Lfx/kotlin/objects/Token$Maker;->make(I)Lfx/kotlin/objects/Token;

    move-result-object v9

    invoke-virtual {v9}, Lfx/kotlin/objects/Token;->getText()Ljava/lang/String;

    move-result-object v9

    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v10, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v9

    .line 164
    sget-object v10, Lfx/kotlin/objects/Config;->INSTANCE:Lfx/kotlin/objects/Config;

    invoke-virtual {v10, v2}, Lfx/kotlin/objects/Config;->get(Ljava/lang/String;)I

    move-result v2

    const-string v11, "q"

    invoke-virtual {v10, v11}, Lfx/kotlin/objects/Config;->get(Ljava/lang/String;)I

    move-result v11

    invoke-virtual {v10}, Lfx/kotlin/objects/Config;->getLoads()I

    move-result v12

    invoke-virtual {v10}, Lfx/kotlin/objects/Config;->order()Ljava/lang/String;

    move-result-object v10

    new-instance v13, Ljava/lang/StringBuilder;

    invoke-direct {v13}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v13, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    .line 165
    sget-object v10, Lfx/kotlin/objects/Registry;->INSTANCE:Lfx/kotlin/objects/Registry;

    invoke-virtual {v10, v4}, Lfx/kotlin/objects/Registry;->make(I)Ljava/lang/String;

    move-result-object v4

    invoke-virtual {v10, v6}, Lfx/kotlin/objects/Registry;->make(I)Ljava/lang/String;

    move-result-object v6

    invoke-static {}, Lfx/kotlin/objects/Registry;->made()I

    move-result v10

    new-instance v11, Ljava/lang/StringBuilder;

    invoke-direct {v11}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v11, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 166
    sget-object v6, Lfx/kotlin/objects/Holder;->Companion:Lfx/kotlin/objects/Holder$Companion;

    invoke-virtual {v6}, Lfx/kotlin/objects/Holder$Companion;->getNames()Ljava/util/List;

    move-result-object v10

    invoke-virtual {v6}, Lfx/kotlin/objects/Holder$Companion;->getInitialised()Z

    move-result v6

    sget-object v11, Lfx/kotlin/objects/Shape;->Companion:Lfx/kotlin/objects/Shape$Companion;

    const/16 v12, 0xb

    invoke-virtual {v11, v12}, Lfx/kotlin/objects/Shape$Companion;->clamp(I)I

    move-result v11

    new-instance v12, Lfx/kotlin/objects/Square;

    invoke-direct {v12}, Lfx/kotlin/objects/Square;-><init>()V

    invoke-virtual {v12}, Lfx/kotlin/objects/Square;->getSides()I

    move-result v12

    new-instance v13, Ljava/lang/StringBuilder;

    invoke-direct {v13}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v13, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v6}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v6, " 8"

    invoke-virtual {v13, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v13}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v6

    .line 167
    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "\n"

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method private static final useAll$lambda$0(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 1

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 153
    invoke-static {p0}, Lfx/kotlin/objects/ObjectsKt;->describe(Lfx/kotlin/objects/Screen;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method private static final useAll$lambda$1(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;
    .registers 1

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 154
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final weigh(Lfx/kotlin/objects/Event;)I
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 31
    instance-of v0, p0, Lfx/kotlin/objects/Event$Tick;

    if-eqz v0, :cond_0

    invoke-virtual {p0}, Lfx/kotlin/objects/Event;->getWeight()I

    move-result p0

    return p0

    .line 32
    :cond_0
    instance-of v0, p0, Lfx/kotlin/objects/Event$Key;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/objects/Event$Key;

    invoke-virtual {v0}, Lfx/kotlin/objects/Event$Key;->getShift()Z

    move-result v0

    invoke-virtual {p0}, Lfx/kotlin/objects/Event;->getWeight()I

    move-result p0

    if-eqz v0, :cond_1

    shl-int/lit8 p0, p0, 0x1

    :cond_1
    return p0

    .line 33
    :cond_2
    sget-object v0, Lfx/kotlin/objects/Event$Quit;->INSTANCE:Lfx/kotlin/objects/Event$Quit;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_3

    const/4 p0, -0x1

    return p0

    .line 30
    :cond_3
    new-instance p0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {p0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw p0
.end method
