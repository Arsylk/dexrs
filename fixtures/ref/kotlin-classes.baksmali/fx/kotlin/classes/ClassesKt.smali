.class public final Lfx/kotlin/classes/ClassesKt;
.super Ljava/lang/Object;
.source "Classes.kt"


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

    .line 160
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/classes/ClassesKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 36

    .line 137
    new-instance v0, Lfx/kotlin/classes/Point;

    const/4 v1, 0x1

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/kotlin/classes/Point;-><init>(II)V

    .line 138
    .local v0, "p":Lfx/kotlin/classes/Point;
    invoke-virtual {v0}, Lfx/kotlin/classes/Point;->component1()I

    move-result v3

    .local v3, "x":I
    invoke-virtual {v0}, Lfx/kotlin/classes/Point;->component2()I

    move-result v4

    .line 139
    .local v4, "y":I
    const/4 v5, 0x0

    const/4 v6, 0x0

    const/4 v7, 0x5

    invoke-static {v0, v6, v7, v1, v5}, Lfx/kotlin/classes/Point;->copy$default(Lfx/kotlin/classes/Point;IIILjava/lang/Object;)Lfx/kotlin/classes/Point;

    move-result-object v5

    .line 140
    .local v5, "q":Lfx/kotlin/classes/Point;
    new-instance v8, Lfx/kotlin/classes/User;

    const/4 v12, 0x6

    const/4 v13, 0x0

    const-string v9, "u"

    const/4 v10, 0x0

    const/4 v11, 0x0

    invoke-direct/range {v8 .. v13}, Lfx/kotlin/classes/User;-><init>(Ljava/lang/String;ILjava/lang/String;ILkotlin/jvm/internal/DefaultConstructorMarker;)V

    .line 141
    .local v8, "u":Lfx/kotlin/classes/User;
    const/4 v9, 0x4

    new-array v9, v9, [Lfx/kotlin/classes/Shape;

    sget-object v10, Lfx/kotlin/classes/Shape$Empty;->INSTANCE:Lfx/kotlin/classes/Shape$Empty;

    aput-object v10, v9, v6

    new-instance v6, Lfx/kotlin/classes/Shape$Circle;

    const-wide/high16 v10, 0x3ff0000000000000L    # 1.0

    invoke-direct {v6, v10, v11}, Lfx/kotlin/classes/Shape$Circle;-><init>(D)V

    aput-object v6, v9, v1

    new-instance v1, Lfx/kotlin/classes/Shape$Rect;

    const-wide/high16 v10, 0x4000000000000000L    # 2.0

    const-wide/high16 v12, 0x4008000000000000L    # 3.0

    invoke-direct {v1, v10, v11, v12, v13}, Lfx/kotlin/classes/Shape$Rect;-><init>(DD)V

    aput-object v1, v9, v2

    new-instance v1, Lfx/kotlin/classes/Shape$Polygon;

    invoke-direct {v1, v7}, Lfx/kotlin/classes/Shape$Polygon;-><init>(I)V

    const/4 v6, 0x3

    aput-object v1, v9, v6

    invoke-static {v9}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v1

    .line 142
    .local v1, "shapes":Ljava/util/List;
    if-lez v3, :cond_0

    new-instance v7, Lfx/kotlin/classes/Result$Ok;

    invoke-direct {v7, v3}, Lfx/kotlin/classes/Result$Ok;-><init>(I)V

    goto :goto_0

    :cond_0
    new-instance v7, Lfx/kotlin/classes/Result$Err;

    const-string v9, "neg"

    invoke-direct {v7, v9}, Lfx/kotlin/classes/Result$Err;-><init>(Ljava/lang/String;)V

    :goto_0
    check-cast v7, Lfx/kotlin/classes/Result;

    .line 143
    .local v7, "r":Lfx/kotlin/classes/Result;
    nop

    .line 144
    instance-of v9, v7, Lfx/kotlin/classes/Result$Ok;

    if-eqz v9, :cond_1

    move-object v9, v7

    check-cast v9, Lfx/kotlin/classes/Result$Ok;

    invoke-virtual {v9}, Lfx/kotlin/classes/Result$Ok;->getValue()I

    move-result v9

    invoke-static {v9}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;

    move-result-object v9

    goto :goto_1

    .line 145
    :cond_1
    instance-of v9, v7, Lfx/kotlin/classes/Result$Err;

    if-eqz v9, :cond_3

    move-object v9, v7

    check-cast v9, Lfx/kotlin/classes/Result$Err;

    invoke-virtual {v9}, Lfx/kotlin/classes/Result$Err;->getMessage()Ljava/lang/String;

    move-result-object v9

    .line 143
    :goto_1
    nop

    .line 147
    .local v9, "text":Ljava/lang/String;
    sget-object v10, Lfx/kotlin/classes/Registry;->INSTANCE:Lfx/kotlin/classes/Registry;

    const-string v11, "a"

    invoke-virtual {v10, v11}, Lfx/kotlin/classes/Registry;->register(Ljava/lang/String;)I

    .line 148
    sget-object v10, Lfx/kotlin/classes/Temperature;->Companion:Lfx/kotlin/classes/Temperature$Companion;

    const-wide/high16 v11, 0x4034000000000000L    # 20.0

    invoke-virtual {v10, v11, v12}, Lfx/kotlin/classes/Temperature$Companion;->fromCelsius(D)Lfx/kotlin/classes/Temperature;

    move-result-object v10

    .line 149
    .local v10, "t":Lfx/kotlin/classes/Temperature;
    new-instance v11, Lfx/kotlin/classes/Outer;

    invoke-direct {v11, v6}, Lfx/kotlin/classes/Outer;-><init>(I)V

    .line 150
    .local v11, "o":Lfx/kotlin/classes/Outer;
    new-instance v12, Lfx/kotlin/classes/Dog;

    const-string v13, "rex"

    invoke-direct {v12, v13}, Lfx/kotlin/classes/Dog;-><init>(Ljava/lang/String;)V

    .line 151
    .local v12, "dog":Lfx/kotlin/classes/Dog;
    new-instance v13, Lfx/kotlin/classes/Vehicle;

    const-string v14, "tag"

    invoke-direct {v13, v6, v14}, Lfx/kotlin/classes/Vehicle;-><init>(ILjava/lang/String;)V

    .line 152
    .local v13, "v":Lfx/kotlin/classes/Vehicle;
    move-object v6, v1

    check-cast v6, Ljava/lang/Iterable;

    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v6

    const-wide/16 v14, 0x0

    :goto_2
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v16

    if-eqz v16, :cond_2

    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v16

    check-cast v16, Lfx/kotlin/classes/Shape;

    .line 162
    nop

    .local v16, "it":Lfx/kotlin/classes/Shape;
    const/16 v17, 0x0

    .line 152
    .local v17, "$i$a$-sumOfDouble-ClassesKt$useAll$1":I
    invoke-virtual/range {v16 .. v16}, Lfx/kotlin/classes/Shape;->area()D

    move-result-wide v16

    .end local v16    # "it":Lfx/kotlin/classes/Shape;
    .end local v17    # "$i$a$-sumOfDouble-ClassesKt$useAll$1":I
    add-double v14, v14, v16

    goto :goto_2

    :cond_2
    sget-object v6, Lfx/kotlin/classes/Planet;->EARTH:Lfx/kotlin/classes/Planet;

    invoke-virtual {v6}, Lfx/kotlin/classes/Planet;->label()Ljava/lang/String;

    move-result-object v6

    sget-object v16, Lfx/kotlin/classes/Planet;->MERCURY:Lfx/kotlin/classes/Planet;

    move/from16 v18, v3

    .end local v3    # "x":I
    .local v18, "x":I
    invoke-virtual/range {v16 .. v16}, Lfx/kotlin/classes/Planet;->gravity()D

    move-result-wide v2

    .line 153
    sget-object v16, Lfx/kotlin/classes/Registry;->INSTANCE:Lfx/kotlin/classes/Registry;

    move-object/from16 v19, v0

    .end local v0    # "p":Lfx/kotlin/classes/Point;
    .local v19, "p":Lfx/kotlin/classes/Point;
    invoke-virtual/range {v16 .. v16}, Lfx/kotlin/classes/Registry;->getCount()I

    move-result v0

    move-object/from16 v16, v10

    move-object/from16 v20, v11

    .end local v10    # "t":Lfx/kotlin/classes/Temperature;
    .end local v11    # "o":Lfx/kotlin/classes/Outer;
    .local v16, "t":Lfx/kotlin/classes/Temperature;
    .local v20, "o":Lfx/kotlin/classes/Outer;
    invoke-virtual/range {v16 .. v16}, Lfx/kotlin/classes/Temperature;->celsius()D

    move-result-wide v10

    sget-object v21, Lfx/kotlin/classes/Temperature;->Companion:Lfx/kotlin/classes/Temperature$Companion;

    invoke-virtual/range {v21 .. v21}, Lfx/kotlin/classes/Temperature$Companion;->getAbsoluteZero()Lfx/kotlin/classes/Temperature;

    move-result-object v21

    move-object/from16 v22, v12

    move-object/from16 v23, v13

    .end local v12    # "dog":Lfx/kotlin/classes/Dog;
    .end local v13    # "v":Lfx/kotlin/classes/Vehicle;
    .local v22, "dog":Lfx/kotlin/classes/Dog;
    .local v23, "v":Lfx/kotlin/classes/Vehicle;
    invoke-virtual/range {v21 .. v21}, Lfx/kotlin/classes/Temperature;->getKelvin()D

    move-result-wide v12

    move-object/from16 v21, v1

    .end local v1    # "shapes":Ljava/util/List;
    .local v21, "shapes":Ljava/util/List;
    sget-object v1, Lfx/kotlin/classes/Token;->Factory:Lfx/kotlin/classes/Token$Factory;

    move-object/from16 v24, v7

    .end local v7    # "r":Lfx/kotlin/classes/Result;
    .local v24, "r":Lfx/kotlin/classes/Result;
    const-string v7, " k "

    invoke-virtual {v1, v7}, Lfx/kotlin/classes/Token$Factory;->of(Ljava/lang/String;)Lfx/kotlin/classes/Token;

    move-result-object v1

    invoke-virtual {v1}, Lfx/kotlin/classes/Token;->getText()Ljava/lang/String;

    move-result-object v1

    .line 154
    new-instance v7, Lfx/kotlin/classes/Outer$Nested;

    move-object/from16 v25, v1

    const/4 v1, 0x2

    invoke-direct {v7, v1}, Lfx/kotlin/classes/Outer$Nested;-><init>(I)V

    invoke-virtual {v7}, Lfx/kotlin/classes/Outer$Nested;->twice()I

    move-result v1

    invoke-virtual/range {v20 .. v20}, Lfx/kotlin/classes/Outer;->makeInner()Lfx/kotlin/classes/Outer$Inner;

    move-result-object v7

    invoke-virtual {v7}, Lfx/kotlin/classes/Outer$Inner;->total()I

    move-result v7

    move/from16 v17, v7

    invoke-virtual/range {v22 .. v22}, Lfx/kotlin/classes/Dog;->describe()Ljava/lang/String;

    move-result-object v7

    move-object/from16 v26, v7

    invoke-virtual/range {v22 .. v22}, Lfx/kotlin/classes/Dog;->getDisplay()Ljava/lang/String;

    move-result-object v7

    move-object/from16 v27, v7

    invoke-virtual/range {v22 .. v22}, Lfx/kotlin/classes/Dog;->greet()Ljava/lang/String;

    move-result-object v7

    move-object/from16 v28, v7

    invoke-virtual/range {v22 .. v22}, Lfx/kotlin/classes/Dog;->id()I

    move-result v7

    .line 155
    move/from16 v29, v7

    invoke-virtual/range {v23 .. v23}, Lfx/kotlin/classes/Vehicle;->getLog()Ljava/lang/String;

    move-result-object v7

    new-instance v30, Lfx/kotlin/classes/Bike;

    invoke-direct/range {v30 .. v30}, Lfx/kotlin/classes/Bike;-><init>()V

    move-object/from16 v31, v7

    invoke-virtual/range {v30 .. v30}, Lfx/kotlin/classes/Bike;->getLog()Ljava/lang/String;

    move-result-object v7

    move-object/from16 v30, v7

    new-instance v7, Lfx/kotlin/classes/Money;

    move-wide/from16 v32, v12

    const-wide/16 v12, 0x96

    invoke-direct {v7, v12, v13}, Lfx/kotlin/classes/Money;-><init>(J)V

    new-instance v12, Lfx/kotlin/classes/Money;

    move-wide/from16 v34, v10

    const-wide/16 v10, 0x1

    invoke-direct {v12, v10, v11}, Lfx/kotlin/classes/Money;-><init>(J)V

    new-instance v13, Lfx/kotlin/classes/Money;

    invoke-direct {v13, v10, v11}, Lfx/kotlin/classes/Money;-><init>(J)V

    invoke-static {v12, v13}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v10

    invoke-virtual/range {v19 .. v19}, Lfx/kotlin/classes/Point;->getNorm()I

    move-result v11

    new-instance v12, Ljava/lang/StringBuilder;

    invoke-direct {v12}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v12, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v14, v15}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v6

    invoke-virtual {v6, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    move-wide/from16 v2, v34

    invoke-virtual {v0, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    move-wide/from16 v2, v32

    invoke-virtual {v0, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v2, v25

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    move/from16 v1, v17

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v1, v26

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v1, v27

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v1, v28

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move/from16 v1, v29

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v1, v31

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v1, v30

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 152
    return-object v0

    .line 143
    .end local v9    # "text":Ljava/lang/String;
    .end local v16    # "t":Lfx/kotlin/classes/Temperature;
    .end local v18    # "x":I
    .end local v19    # "p":Lfx/kotlin/classes/Point;
    .end local v20    # "o":Lfx/kotlin/classes/Outer;
    .end local v21    # "shapes":Ljava/util/List;
    .end local v22    # "dog":Lfx/kotlin/classes/Dog;
    .end local v23    # "v":Lfx/kotlin/classes/Vehicle;
    .end local v24    # "r":Lfx/kotlin/classes/Result;
    .restart local v0    # "p":Lfx/kotlin/classes/Point;
    .restart local v1    # "shapes":Ljava/util/List;
    .restart local v3    # "x":I
    .restart local v7    # "r":Lfx/kotlin/classes/Result;
    :cond_3
    move-object/from16 v19, v0

    .end local v0    # "p":Lfx/kotlin/classes/Point;
    .restart local v19    # "p":Lfx/kotlin/classes/Point;
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method
