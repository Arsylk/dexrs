.class public final Lfx/kotlin/classes/ClassesKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nClasses.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Classes.kt\nfx/kotlin/classes/ClassesKt\n+ 2 fake.kt\nkotlin/jvm/internal/FakeKt\n*L\n1#1,161:1\n1#2:162\n*E\n"
.end annotation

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

    .line 159
    invoke-static {}, Lfx/kotlin/classes/ClassesKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/classes/ClassesKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 29

    .line 137
    new-instance v0, Lfx/kotlin/classes/Point;

    const/4 v1, 0x1

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/kotlin/classes/Point;-><init>(II)V

    .line 138
    invoke-virtual {v0}, Lfx/kotlin/classes/Point;->component1()I

    move-result v3

    invoke-virtual {v0}, Lfx/kotlin/classes/Point;->component2()I

    move-result v4

    const/4 v5, 0x0

    const/4 v6, 0x0

    const/4 v7, 0x5

    .line 139
    invoke-static {v0, v6, v7, v1, v5}, Lfx/kotlin/classes/Point;->copy$default(Lfx/kotlin/classes/Point;IIILjava/lang/Object;)Lfx/kotlin/classes/Point;

    move-result-object v5

    .line 140
    new-instance v8, Lfx/kotlin/classes/User;

    const/4 v12, 0x6

    const/4 v13, 0x0

    const-string v9, "u"

    const/4 v10, 0x0

    const/4 v11, 0x0

    invoke-direct/range {v8 .. v13}, Lfx/kotlin/classes/User;-><init>(Ljava/lang/String;ILjava/lang/String;ILkotlin/jvm/internal/DefaultConstructorMarker;)V

    .line 141
    new-instance v9, Lfx/kotlin/classes/Shape$Circle;

    const-wide/high16 v10, 0x3ff0000000000000L    # 1.0

    invoke-direct {v9, v10, v11}, Lfx/kotlin/classes/Shape$Circle;-><init>(D)V

    new-instance v10, Lfx/kotlin/classes/Shape$Rect;

    const-wide/high16 v11, 0x4000000000000000L    # 2.0

    const-wide/high16 v13, 0x4008000000000000L    # 3.0

    invoke-direct {v10, v11, v12, v13, v14}, Lfx/kotlin/classes/Shape$Rect;-><init>(DD)V

    new-instance v11, Lfx/kotlin/classes/Shape$Polygon;

    invoke-direct {v11, v7}, Lfx/kotlin/classes/Shape$Polygon;-><init>(I)V

    const/4 v7, 0x4

    new-array v7, v7, [Lfx/kotlin/classes/Shape;

    sget-object v12, Lfx/kotlin/classes/Shape$Empty;->INSTANCE:Lfx/kotlin/classes/Shape$Empty;

    aput-object v12, v7, v6

    aput-object v9, v7, v1

    aput-object v10, v7, v2

    const/4 v1, 0x3

    aput-object v11, v7, v1

    invoke-static {v7}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v6

    if-lez v3, :cond_0

    .line 142
    new-instance v7, Lfx/kotlin/classes/Result$Ok;

    invoke-direct {v7, v3}, Lfx/kotlin/classes/Result$Ok;-><init>(I)V

    goto :goto_0

    :cond_0
    new-instance v7, Lfx/kotlin/classes/Result$Err;

    const-string v3, "neg"

    invoke-direct {v7, v3}, Lfx/kotlin/classes/Result$Err;-><init>(Ljava/lang/String;)V

    .line 144
    :goto_0
    instance-of v3, v7, Lfx/kotlin/classes/Result$Ok;

    if-eqz v3, :cond_1

    check-cast v7, Lfx/kotlin/classes/Result$Ok;

    invoke-virtual {v7}, Lfx/kotlin/classes/Result$Ok;->getValue()I

    move-result v3

    invoke-static {v3}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;

    move-result-object v3

    goto :goto_1

    .line 145
    :cond_1
    instance-of v3, v7, Lfx/kotlin/classes/Result$Err;

    if-eqz v3, :cond_3

    check-cast v7, Lfx/kotlin/classes/Result$Err;

    invoke-virtual {v7}, Lfx/kotlin/classes/Result$Err;->getMessage()Ljava/lang/String;

    move-result-object v3

    .line 147
    :goto_1
    sget-object v7, Lfx/kotlin/classes/Registry;->INSTANCE:Lfx/kotlin/classes/Registry;

    const-string v9, "a"

    invoke-virtual {v7, v9}, Lfx/kotlin/classes/Registry;->register(Ljava/lang/String;)I

    .line 148
    sget-object v7, Lfx/kotlin/classes/Temperature;->Companion:Lfx/kotlin/classes/Temperature$Companion;

    const-wide/high16 v9, 0x4034000000000000L    # 20.0

    invoke-virtual {v7, v9, v10}, Lfx/kotlin/classes/Temperature$Companion;->fromCelsius(D)Lfx/kotlin/classes/Temperature;

    move-result-object v7

    .line 149
    new-instance v9, Lfx/kotlin/classes/Outer;

    invoke-direct {v9, v1}, Lfx/kotlin/classes/Outer;-><init>(I)V

    .line 150
    new-instance v10, Lfx/kotlin/classes/Dog;

    const-string v11, "rex"

    invoke-direct {v10, v11}, Lfx/kotlin/classes/Dog;-><init>(Ljava/lang/String;)V

    .line 151
    new-instance v11, Lfx/kotlin/classes/Vehicle;

    const-string v12, "tag"

    invoke-direct {v11, v1, v12}, Lfx/kotlin/classes/Vehicle;-><init>(ILjava/lang/String;)V

    .line 152
    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v1

    const-wide/16 v12, 0x0

    :goto_2
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v6

    if-eqz v6, :cond_2

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v6

    check-cast v6, Lfx/kotlin/classes/Shape;

    invoke-virtual {v6}, Lfx/kotlin/classes/Shape;->area()D

    move-result-wide v14

    add-double/2addr v12, v14

    goto :goto_2

    :cond_2
    sget-object v1, Lfx/kotlin/classes/Planet;->EARTH:Lfx/kotlin/classes/Planet;

    invoke-virtual {v1}, Lfx/kotlin/classes/Planet;->label()Ljava/lang/String;

    move-result-object v1

    sget-object v6, Lfx/kotlin/classes/Planet;->MERCURY:Lfx/kotlin/classes/Planet;

    invoke-virtual {v6}, Lfx/kotlin/classes/Planet;->gravity()D

    move-result-wide v14

    .line 153
    sget-object v6, Lfx/kotlin/classes/Registry;->INSTANCE:Lfx/kotlin/classes/Registry;

    invoke-virtual {v6}, Lfx/kotlin/classes/Registry;->getCount()I

    move-result v6

    move-object/from16 v17, v3

    invoke-virtual {v7}, Lfx/kotlin/classes/Temperature;->celsius()D

    move-result-wide v2

    sget-object v7, Lfx/kotlin/classes/Temperature;->Companion:Lfx/kotlin/classes/Temperature$Companion;

    invoke-virtual {v7}, Lfx/kotlin/classes/Temperature$Companion;->getAbsoluteZero()Lfx/kotlin/classes/Temperature;

    move-result-object v7

    move-object/from16 v18, v9

    move-object/from16 v19, v10

    invoke-virtual {v7}, Lfx/kotlin/classes/Temperature;->getKelvin()D

    move-result-wide v9

    sget-object v7, Lfx/kotlin/classes/Token;->Factory:Lfx/kotlin/classes/Token$Factory;

    move-object/from16 v20, v0

    const-string v0, " k "

    invoke-virtual {v7, v0}, Lfx/kotlin/classes/Token$Factory;->of(Ljava/lang/String;)Lfx/kotlin/classes/Token;

    move-result-object v0

    invoke-virtual {v0}, Lfx/kotlin/classes/Token;->getText()Ljava/lang/String;

    move-result-object v0

    .line 154
    new-instance v7, Lfx/kotlin/classes/Outer$Nested;

    move-object/from16 v21, v11

    const/4 v11, 0x2

    invoke-direct {v7, v11}, Lfx/kotlin/classes/Outer$Nested;-><init>(I)V

    invoke-virtual {v7}, Lfx/kotlin/classes/Outer$Nested;->twice()I

    move-result v7

    invoke-virtual/range {v18 .. v18}, Lfx/kotlin/classes/Outer;->makeInner()Lfx/kotlin/classes/Outer$Inner;

    move-result-object v11

    invoke-virtual {v11}, Lfx/kotlin/classes/Outer$Inner;->total()I

    move-result v11

    move/from16 v16, v11

    invoke-virtual/range {v19 .. v19}, Lfx/kotlin/classes/Dog;->describe()Ljava/lang/String;

    move-result-object v11

    move-object/from16 v18, v11

    invoke-virtual/range {v19 .. v19}, Lfx/kotlin/classes/Animal;->getDisplay()Ljava/lang/String;

    move-result-object v11

    move-object/from16 v22, v11

    invoke-virtual/range {v19 .. v19}, Lfx/kotlin/classes/Animal;->greet()Ljava/lang/String;

    move-result-object v11

    move-object/from16 v23, v11

    invoke-virtual/range {v19 .. v19}, Lfx/kotlin/classes/Animal;->id()I

    move-result v11

    move/from16 v19, v11

    .line 155
    invoke-virtual/range {v21 .. v21}, Lfx/kotlin/classes/Vehicle;->getLog()Ljava/lang/String;

    move-result-object v11

    new-instance v21, Lfx/kotlin/classes/Bike;

    invoke-direct/range {v21 .. v21}, Lfx/kotlin/classes/Bike;-><init>()V

    move-object/from16 v24, v11

    invoke-virtual/range {v21 .. v21}, Lfx/kotlin/classes/Vehicle;->getLog()Ljava/lang/String;

    move-result-object v11

    move-object/from16 v21, v11

    new-instance v11, Lfx/kotlin/classes/Money;

    move-wide/from16 v25, v9

    const-wide/16 v9, 0x96

    invoke-direct {v11, v9, v10}, Lfx/kotlin/classes/Money;-><init>(J)V

    new-instance v9, Lfx/kotlin/classes/Money;

    move-object/from16 v27, v11

    const-wide/16 v10, 0x1

    invoke-direct {v9, v10, v11}, Lfx/kotlin/classes/Money;-><init>(J)V

    move/from16 v28, v7

    new-instance v7, Lfx/kotlin/classes/Money;

    invoke-direct {v7, v10, v11}, Lfx/kotlin/classes/Money;-><init>(J)V

    invoke-static {v9, v7}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v7

    invoke-virtual/range {v20 .. v20}, Lfx/kotlin/classes/Point;->getNorm()I

    move-result v9

    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    move-object/from16 v11, v17

    invoke-virtual {v10, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v12, v13}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v14, v15}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-wide/from16 v1, v25

    invoke-virtual {v10, v1, v2}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move/from16 v0, v28

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move/from16 v0, v16

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-object/from16 v0, v18

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v22

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v23

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move/from16 v0, v19

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-object/from16 v0, v24

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v21

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v27

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v7}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0

    .line 143
    :cond_3
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method
