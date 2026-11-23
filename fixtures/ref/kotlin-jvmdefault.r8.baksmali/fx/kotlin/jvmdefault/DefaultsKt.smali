.class public final Lfx/kotlin/jvmdefault/DefaultsKt;
.super Ljava/lang/Object;
.source "SourceFile"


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
.method public static synthetic $r8$lambda$pEANZchwj3Mdso3EJehhGcdKEfE(I)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/jvmdefault/DefaultsKt;->useAll$lambda$0(I)I

    move-result p0

    return p0
.end method

.method public static final main()V
    .registers 2

    .line 98
    invoke-static {}, Lfx/kotlin/jvmdefault/DefaultsKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/jvmdefault/DefaultsKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 14

    .line 83
    new-instance v0, Lfx/kotlin/jvmdefault/Person;

    const-string v1, "Ada"

    invoke-direct {v0, v1}, Lfx/kotlin/jvmdefault/Person;-><init>(Ljava/lang/String;)V

    .line 84
    invoke-interface {v0}, Lfx/kotlin/jvmdefault/Named;->getTitle()Ljava/lang/String;

    move-result-object v1

    const-string v2, "Bob"

    invoke-interface {v0, v2}, Lfx/kotlin/jvmdefault/Loud;->greet(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v2

    invoke-interface {v0}, Lfx/kotlin/jvmdefault/Named;->shout()Ljava/lang/String;

    move-result-object v0

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v1, " "

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 85
    new-instance v2, Lfx/kotlin/jvmdefault/Counter;

    const/4 v3, 0x5

    invoke-direct {v2, v3}, Lfx/kotlin/jvmdefault/Counter;-><init>(I)V

    const/4 v4, 0x3

    invoke-interface {v2, v4}, Lfx/kotlin/jvmdefault/Source;->take(I)Ljava/util/List;

    move-result-object v2

    new-instance v4, Lfx/kotlin/jvmdefault/Counter;

    const/4 v5, 0x2

    invoke-direct {v4, v5}, Lfx/kotlin/jvmdefault/Counter;-><init>(I)V

    invoke-interface {v4, v3}, Lfx/kotlin/jvmdefault/Source;->take(I)Ljava/util/List;

    move-result-object v4

    new-instance v6, Ljava/lang/StringBuilder;

    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v6, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v6, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v6}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    .line 86
    new-instance v4, Lfx/kotlin/jvmdefault/Both;

    invoke-direct {v4}, Lfx/kotlin/jvmdefault/Both;-><init>()V

    .line 87
    invoke-virtual {v4}, Lfx/kotlin/jvmdefault/Both;->side()Ljava/lang/String;

    move-result-object v6

    invoke-interface {v4}, Lfx/kotlin/jvmdefault/Left;->depth()I

    move-result v4

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v7}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    .line 88
    new-instance v6, Lfx/kotlin/jvmdefault/DefaultsKt$0;

    invoke-direct {v6}, Ljava/lang/Object;-><init>()V

    .line 89
    invoke-static {v5}, Lfx/kotlin/jvmdefault/DefaultsKt;->$r8$lambda$pEANZchwj3Mdso3EJehhGcdKEfE(I)I

    move-result v7

    invoke-interface {v6, v5}, Lfx/kotlin/jvmdefault/Mapper;->twice(I)I

    move-result v6

    new-instance v8, Ljava/lang/StringBuilder;

    invoke-direct {v8}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v8, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v8}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v6

    .line 90
    new-instance v7, Lfx/kotlin/jvmdefault/Plain;

    invoke-direct {v7}, Lfx/kotlin/jvmdefault/Plain;-><init>()V

    const/4 v11, 0x6

    const/4 v12, 0x0

    const/16 v8, 0xff

    const/4 v9, 0x0

    const/4 v10, 0x0

    .line 91
    invoke-static/range {v7 .. v12}, Lfx/kotlin/jvmdefault/Formatter;->format$default(Lfx/kotlin/jvmdefault/Formatter;IILjava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v13

    const/4 v11, 0x4

    const/16 v9, 0x10

    invoke-static/range {v7 .. v12}, Lfx/kotlin/jvmdefault/Formatter;->format$default(Lfx/kotlin/jvmdefault/Formatter;IILjava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v8

    const-string v9, "0b"

    invoke-interface {v7, v3, v5, v9}, Lfx/kotlin/jvmdefault/Formatter;->format(IILjava/lang/String;)Ljava/lang/String;

    move-result-object v3

    invoke-interface {v7}, Lfx/kotlin/jvmdefault/Left;->side()Ljava/lang/String;

    move-result-object v5

    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v7, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v7}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 92
    new-instance v5, Lfx/kotlin/jvmdefault/Impl;

    const-string v7, "abc"

    invoke-direct {v5, v7}, Lfx/kotlin/jvmdefault/Impl;-><init>(Ljava/lang/String;)V

    .line 93
    invoke-virtual {v5}, Lfx/kotlin/jvmdefault/Base;->getTitle()Ljava/lang/String;

    move-result-object v7

    const-string v8, "x"

    invoke-interface {v5, v8}, Lfx/kotlin/jvmdefault/Named;->greet(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v5

    new-instance v8, Ljava/lang/StringBuilder;

    invoke-direct {v8}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v8, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 94
    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    const-string v0, "\n"

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method private static final useAll$lambda$0(I)I
    .registers 1

    mul-int/lit8 p0, p0, 0x3

    return p0
.end method
