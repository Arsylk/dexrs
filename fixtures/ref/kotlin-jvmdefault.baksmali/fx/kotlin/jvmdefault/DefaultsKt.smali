.class public final Lfx/kotlin/jvmdefault/DefaultsKt;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000c\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0002\u001a\u0006\u0010\u0000\u001a\u00020\u0001\u001a\u0006\u0010\u0002\u001a\u00020\u0003"
    }
    d2 = {
        "useAll",
        "",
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
.method public static final main()V
    .registers 2

    .line 98
    invoke-static {}, Lfx/kotlin/jvmdefault/DefaultsKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 99
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/jvmdefault/DefaultsKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 18

    .line 83
    new-instance v0, Lfx/kotlin/jvmdefault/Person;

    const-string v1, "Ada"

    invoke-direct {v0, v1}, Lfx/kotlin/jvmdefault/Person;-><init>(Ljava/lang/String;)V

    .line 84
    .local v0, "p":Lfx/kotlin/jvmdefault/Person;
    invoke-virtual {v0}, Lfx/kotlin/jvmdefault/Person;->getTitle()Ljava/lang/String;

    move-result-object v1

    const-string v2, "Bob"

    invoke-virtual {v0, v2}, Lfx/kotlin/jvmdefault/Person;->greet(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v0}, Lfx/kotlin/jvmdefault/Person;->shout()Ljava/lang/String;

    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v4, " "

    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 85
    .local v1, "a":Ljava/lang/String;
    new-instance v2, Lfx/kotlin/jvmdefault/Counter;

    const/4 v3, 0x5

    invoke-direct {v2, v3}, Lfx/kotlin/jvmdefault/Counter;-><init>(I)V

    const/4 v5, 0x3

    invoke-virtual {v2, v5}, Lfx/kotlin/jvmdefault/Counter;->take(I)Ljava/util/List;

    move-result-object v2

    new-instance v5, Lfx/kotlin/jvmdefault/Counter;

    const/4 v6, 0x2

    invoke-direct {v5, v6}, Lfx/kotlin/jvmdefault/Counter;-><init>(I)V

    invoke-virtual {v5, v3}, Lfx/kotlin/jvmdefault/Counter;->take(I)Ljava/util/List;

    move-result-object v5

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    .line 86
    .local v2, "b":Ljava/lang/String;
    new-instance v5, Lfx/kotlin/jvmdefault/Both;

    invoke-direct {v5}, Lfx/kotlin/jvmdefault/Both;-><init>()V

    .line 87
    .local v5, "both":Lfx/kotlin/jvmdefault/Both;
    invoke-virtual {v5}, Lfx/kotlin/jvmdefault/Both;->side()Ljava/lang/String;

    move-result-object v7

    invoke-virtual {v5}, Lfx/kotlin/jvmdefault/Both;->depth()I

    move-result v8

    new-instance v9, Ljava/lang/StringBuilder;

    invoke-direct {v9}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v9, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v7

    invoke-virtual {v7}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v7

    .line 88
    .local v7, "c":Ljava/lang/String;
    new-instance v8, Lfx/kotlin/jvmdefault/DefaultsKt$0;

    invoke-direct {v8}, Lfx/kotlin/jvmdefault/DefaultsKt$0;-><init>()V

    .line 89
    .local v8, "m":Lfx/kotlin/jvmdefault/Mapper;
    invoke-interface {v8, v6}, Lfx/kotlin/jvmdefault/Mapper;->map(I)I

    move-result v9

    invoke-interface {v8, v6}, Lfx/kotlin/jvmdefault/Mapper;->twice(I)I

    move-result v10

    new-instance v11, Ljava/lang/StringBuilder;

    invoke-direct {v11}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v11, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v9

    invoke-virtual {v9, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v9

    invoke-virtual {v9, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v9

    invoke-virtual {v9}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v9

    .line 90
    .local v9, "d":Ljava/lang/String;
    new-instance v10, Lfx/kotlin/jvmdefault/Plain;

    invoke-direct {v10}, Lfx/kotlin/jvmdefault/Plain;-><init>()V

    .line 91
    .local v10, "plain":Lfx/kotlin/jvmdefault/Plain;
    move-object v11, v10

    check-cast v11, Lfx/kotlin/jvmdefault/Formatter;

    const/4 v15, 0x6

    const/16 v16, 0x0

    const/16 v12, 0xff

    const/4 v13, 0x0

    const/4 v14, 0x0

    invoke-static/range {v11 .. v16}, Lfx/kotlin/jvmdefault/Formatter;->format$default(Lfx/kotlin/jvmdefault/Formatter;IILjava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v11

    move-object v12, v10

    check-cast v12, Lfx/kotlin/jvmdefault/Formatter;

    const/16 v16, 0x4

    const/16 v17, 0x0

    const/16 v13, 0xff

    const/16 v14, 0x10

    const/4 v15, 0x0

    invoke-static/range {v12 .. v17}, Lfx/kotlin/jvmdefault/Formatter;->format$default(Lfx/kotlin/jvmdefault/Formatter;IILjava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v12

    const-string v13, "0b"

    invoke-virtual {v10, v3, v6, v13}, Lfx/kotlin/jvmdefault/Plain;->format(IILjava/lang/String;)Ljava/lang/String;

    move-result-object v3

    invoke-virtual {v10}, Lfx/kotlin/jvmdefault/Plain;->side()Ljava/lang/String;

    move-result-object v6

    new-instance v13, Ljava/lang/StringBuilder;

    invoke-direct {v13}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v13, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 92
    .local v3, "e":Ljava/lang/String;
    new-instance v6, Lfx/kotlin/jvmdefault/Impl;

    const-string v11, "abc"

    invoke-direct {v6, v11}, Lfx/kotlin/jvmdefault/Impl;-><init>(Ljava/lang/String;)V

    .line 93
    .local v6, "impl":Lfx/kotlin/jvmdefault/Impl;
    invoke-virtual {v6}, Lfx/kotlin/jvmdefault/Impl;->getTitle()Ljava/lang/String;

    move-result-object v11

    const-string v12, "x"

    invoke-virtual {v6, v12}, Lfx/kotlin/jvmdefault/Impl;->greet(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v12

    new-instance v13, Ljava/lang/StringBuilder;

    invoke-direct {v13}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v13, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 94
    .local v4, "f":Ljava/lang/String;
    new-instance v11, Ljava/lang/StringBuilder;

    invoke-direct {v11}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v11, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    const-string v12, "\n"

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v11

    return-object v11
.end method

.method static final useAll$lambda$0(I)I
    .registers 2
    .param p0, "it"    # I

    .line 88
    mul-int/lit8 v0, p0, 0x3

    return v0
.end method
