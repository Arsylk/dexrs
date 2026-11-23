.class public final Lfx/kotlin/classes/ClassesKt;
.super Ljava/lang/Object;
.source "r8-map-id-b420f55be17853ebf3cbc4eb8e82c246aa573c4c19a8a18d9041d6b4c4c8b3c2"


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

    .line 1
    invoke-static {}, Lfx/kotlin/classes/ClassesKt;->useAll()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    .line 6
    .line 7
    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    .line 11
    invoke-static {}, Lfx/kotlin/classes/ClassesKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 18

    .line 1
    new-instance v0, Lc;

    .line 2
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 3
    new-instance v1, Lj;

    .line 4
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    .line 5
    new-instance v2, Le;

    .line 6
    invoke-direct {v2}, Ljava/lang/Object;-><init>()V

    .line 7
    new-instance v3, Lh;

    .line 8
    invoke-direct {v3}, Ljava/lang/Object;-><init>()V

    .line 9
    new-instance v4, Lg;

    .line 10
    invoke-direct {v4}, Ljava/lang/Object;-><init>()V

    const/4 v5, 0x4

    .line 11
    new-array v5, v5, [Li;

    const/4 v6, 0x0

    sget-object v7, Lf;->a:Lf;

    aput-object v7, v5, v6

    const/4 v8, 0x1

    aput-object v2, v5, v8

    const/4 v2, 0x2

    aput-object v3, v5, v2

    const/4 v3, 0x3

    aput-object v4, v5, v3

    .line 12
    invoke-static {v5}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v3

    .line 13
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 14
    invoke-static {v8}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;

    move-result-object v4

    .line 15
    sget-object v5, Ld;->a:Ljava/util/ArrayList;

    const-string v9, "a"

    invoke-virtual {v5, v9}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 16
    sget v9, Ld;->b:I

    add-int/2addr v9, v8

    sput v9, Ld;->b:I

    .line 17
    invoke-virtual {v5}, Ljava/util/ArrayList;->size()I

    .line 18
    const-string v5, "init(3)"

    .line 19
    const-string v9, ";tag"

    invoke-virtual {v5, v9}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v5

    .line 20
    invoke-interface {v3}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v3

    const-wide/16 v9, 0x0

    move-wide v11, v9

    :goto_0
    invoke-interface {v3}, Ljava/util/Iterator;->hasNext()Z

    move-result v13

    if-eqz v13, :cond_4

    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v13

    check-cast v13, Li;

    .line 21
    invoke-virtual {v13, v7}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v14

    if-eqz v14, :cond_0

    move-wide v13, v9

    goto :goto_1

    .line 22
    :cond_0
    instance-of v14, v13, Le;

    if-eqz v14, :cond_1

    const-wide v13, 0x400921f9f01b866eL    # 3.14159

    goto :goto_1

    .line 23
    :cond_1
    instance-of v14, v13, Lh;

    if-eqz v14, :cond_2

    const-wide/high16 v13, 0x4018000000000000L    # 6.0

    goto :goto_1

    .line 24
    :cond_2
    instance-of v13, v13, Lg;

    if-eqz v13, :cond_3

    const-wide/high16 v13, 0x4014000000000000L    # 5.0

    :goto_1
    add-double/2addr v11, v13

    goto :goto_0

    .line 25
    :cond_3
    new-instance v0, Lb;

    .line 26
    invoke-direct {v0}, Ljava/lang/RuntimeException;-><init>()V

    .line 27
    throw v0

    .line 28
    :cond_4
    sget v3, Ld;->b:I

    move v9, v2

    move v7, v6

    move v10, v7

    .line 29
    :goto_2
    const-string v13, " k "

    if-gt v7, v9, :cond_9

    if-nez v10, :cond_5

    move v14, v7

    goto :goto_3

    :cond_5
    move v14, v9

    .line 30
    :goto_3
    invoke-virtual {v13, v14}, Ljava/lang/String;->charAt(I)C

    move-result v14

    .line 31
    invoke-static {v14}, Ljava/lang/Character;->isWhitespace(C)Z

    move-result v15

    if-nez v15, :cond_6

    invoke-static {v14}, Ljava/lang/Character;->isSpaceChar(C)Z

    move-result v14

    if-nez v14, :cond_6

    move v14, v6

    goto :goto_4

    :cond_6
    move v14, v8

    :goto_4
    if-nez v10, :cond_8

    if-nez v14, :cond_7

    move v10, v8

    goto :goto_2

    :cond_7
    add-int/lit8 v7, v7, 0x1

    goto :goto_2

    :cond_8
    if-eqz v14, :cond_9

    add-int/lit8 v9, v9, -0x1

    goto :goto_2

    :cond_9
    add-int/2addr v9, v8

    .line 32
    invoke-virtual {v13, v7, v9}, Ljava/lang/String;->subSequence(II)Ljava/lang/CharSequence;

    move-result-object v7

    .line 33
    invoke-virtual {v7}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object v7

    .line 34
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 35
    const-string v9, "rex has 4 legs and says woof"

    .line 36
    const-string v10, "!"

    invoke-virtual {v9, v10}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v9

    .line 37
    new-instance v10, La;

    const-wide/16 v13, 0x96

    invoke-direct {v10, v13, v14}, La;-><init>(J)V

    new-instance v13, La;

    const-wide/16 v14, 0x1

    invoke-direct {v13, v14, v15}, La;-><init>(J)V

    .line 38
    iget-short v13, v13, La;->a:S

    move-wide/from16 v16, v14

    int-to-long v14, v13

    cmp-long v13, v14, v16

    if-nez v13, :cond_a

    move v6, v8

    .line 39
    :cond_a
    new-instance v8, Ljava/lang/StringBuilder;

    invoke-direct {v8}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v8, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v11, v12}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    const-string v0, "home3.7030267229659395"

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v0, "20.00.0"

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "44"

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "[rex]hi rex4"

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "init(2)"

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v8, v6}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    const/4 v0, 0x5

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v8}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
