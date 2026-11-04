.class public final Lfx/kotlin/delegation/DelegationKt;
.super Ljava/lang/Object;
.source "Delegation.kt"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nDelegation.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Delegation.kt\nfx/kotlin/delegation/DelegationKt\n+ 2 Delegates.kt\nkotlin/properties/Delegates\n*L\n1#1,119:1\n33#2,3:120\n*S KotlinDebug\n*F\n+ 1 Delegation.kt\nfx/kotlin/delegation/DelegationKt\n*L\n90#1:120,3\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000*\n\u0000\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0004\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010 \n\u0002\u0008\u0005\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0002\n\u0002\u0008\u0002\u001a\'\u0010\u0000\u001a\u0010\u0012\u0006\u0012\u0004\u0018\u00010\u0002\u0012\u0004\u0012\u0002H\u00030\u0001\"\u0004\u0008\u0000\u0010\u00032\u0006\u0010\u0004\u001a\u0002H\u0003\u00a2\u0006\u0002\u0010\u0005\u001a\u0006\u0010\u0006\u001a\u00020\u0007\u001a\u0006\u0010\u000e\u001a\u00020\u000f\u001a\u0006\u0010\u0010\u001a\u00020\u0011\"!\u0010\u0008\u001a\u0008\u0012\u0004\u0012\u00020\u00070\t8FX\u0086\u0084\u0002\u00a2\u0006\u000c\n\u0004\u0008\u000c\u0010\r\u001a\u0004\u0008\n\u0010\u000b\u00b2\u0006\n\u0010\u0012\u001a\u00020\u0007X\u008a\u0084\u0002\u00b2\u0006\n\u0010\u0013\u001a\u00020\u0007X\u008a\u008e\u0002"
    }
    d2 = {
        "constant",
        "Lkotlin/properties/ReadOnlyProperty;",
        "",
        "T",
        "v",
        "(Ljava/lang/Object;)Lkotlin/properties/ReadOnlyProperty;",
        "localDelegate",
        "",
        "topLazy",
        "",
        "getTopLazy",
        "()Ljava/util/List;",
        "topLazy$delegate",
        "Lkotlin/Lazy;",
        "useAll",
        "",
        "main",
        "",
        "lazyLocal",
        "observedLocal"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field static final synthetic $$delegatedProperties:[Lkotlin/reflect/KProperty;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "[",
            "Lkotlin/reflect/KProperty<",
            "Ljava/lang/Object;",
            ">;"
        }
    .end annotation
.end field

.field private static final topLazy$delegate:Lkotlin/Lazy;


# direct methods
.method static constructor <clinit>()V
    .registers 6

    const/4 v0, 0x1

    new-array v1, v0, [Lkotlin/reflect/KProperty;

    new-instance v2, Lkotlin/jvm/internal/MutablePropertyReference0Impl;

    const-string v3, "observedLocal"

    const-string v4, "<v#1>"

    const-class v5, Lfx/kotlin/delegation/DelegationKt;

    invoke-direct {v2, v5, v3, v4, v0}, Lkotlin/jvm/internal/MutablePropertyReference0Impl;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    const/4 v0, 0x0

    aput-object v2, v1, v0

    sput-object v1, Lfx/kotlin/delegation/DelegationKt;->$$delegatedProperties:[Lkotlin/reflect/KProperty;

    new-instance v0, Lfx/kotlin/delegation/DelegationKt$2;

    invoke-direct {v0}, Lfx/kotlin/delegation/DelegationKt$2;-><init>()V

    invoke-static {v0}, Lkotlin/LazyKt;->lazy(Lkotlin/jvm/functions/Function0;)Lkotlin/Lazy;

    move-result-object v0

    sput-object v0, Lfx/kotlin/delegation/DelegationKt;->topLazy$delegate:Lkotlin/Lazy;

    return-void
.end method

.method public static final constant(Ljava/lang/Object;)Lkotlin/properties/ReadOnlyProperty;
    .registers 2
    .param p0, "v"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(TT;)",
            "Lkotlin/properties/ReadOnlyProperty<",
            "Ljava/lang/Object;",
            "TT;>;"
        }
    .end annotation

    .line 52
    new-instance v0, Lfx/kotlin/delegation/DelegationKt$0;

    invoke-direct {v0, p0}, Lfx/kotlin/delegation/DelegationKt$0;-><init>(Ljava/lang/Object;)V

    return-object v0
.end method

.method static final constant$lambda$0(Ljava/lang/Object;Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;
    .registers 3
    .param p0, "$v"    # Ljava/lang/Object;

    const-string p1, "<unused var>"

    invoke-static {p2, p1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 52
    return-object p0
.end method

.method public static final getTopLazy()Ljava/util/List;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 96
    sget-object v0, Lfx/kotlin/delegation/DelegationKt;->topLazy$delegate:Lkotlin/Lazy;

    invoke-interface {v0}, Lkotlin/Lazy;->getValue()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/util/List;

    return-object v0
.end method

.method public static final localDelegate()I
    .registers 6

    .line 89
    new-instance v0, Lfx/kotlin/delegation/DelegationKt$1;

    invoke-direct {v0}, Lfx/kotlin/delegation/DelegationKt$1;-><init>()V

    invoke-static {v0}, Lkotlin/LazyKt;->lazy(Lkotlin/jvm/functions/Function0;)Lkotlin/Lazy;

    move-result-object v0

    .line 90
    .local v0, "lazyLocal$delegate":Lkotlin/Lazy;
    sget-object v1, Lkotlin/properties/Delegates;->INSTANCE:Lkotlin/properties/Delegates;

    .local v1, "this_$iv":Lkotlin/properties/Delegates;
    const/4 v2, 0x1

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    .local v3, "initialValue$iv":Ljava/lang/Object;
    const/4 v4, 0x0

    .line 120
    .local v4, "$i$f$observable":I
    new-instance v5, Lfx/kotlin/delegation/DelegationKt$localDelegate$$inlined$observable$1;

    invoke-direct {v5, v3}, Lfx/kotlin/delegation/DelegationKt$localDelegate$$inlined$observable$1;-><init>(Ljava/lang/Object;)V

    check-cast v5, Lkotlin/properties/ReadWriteProperty;

    .line 122
    nop

    .line 90
    .end local v1    # "this_$iv":Lkotlin/properties/Delegates;
    .end local v3    # "initialValue$iv":Ljava/lang/Object;
    .end local v4    # "$i$f$observable":I
    nop

    .line 91
    .local v5, "observedLocal$delegate":Lkotlin/properties/ReadWriteProperty;
    invoke-static {v0}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$1(Lkotlin/Lazy;)I

    move-result v1

    add-int/2addr v1, v2

    invoke-static {v5, v1}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$4(Lkotlin/properties/ReadWriteProperty;I)V

    .line 92
    invoke-static {v5}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$3(Lkotlin/properties/ReadWriteProperty;)I

    move-result v1

    return v1
.end method

.method static final localDelegate$lambda$0()I
    .registers 1

    .line 89
    const/4 v0, 0x5

    return v0
.end method

.method private static final localDelegate$lambda$1(Lkotlin/Lazy;)I
    .registers 2
    .param p0, "$lazyLocal$delegate"    # Lkotlin/Lazy;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/Lazy<",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    .line 89
    invoke-interface {p0}, Lkotlin/Lazy;->getValue()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    return v0
.end method

.method private static final localDelegate$lambda$3(Lkotlin/properties/ReadWriteProperty;)I
    .registers 3
    .param p0, "$observedLocal$delegate"    # Lkotlin/properties/ReadWriteProperty;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/properties/ReadWriteProperty<",
            "Ljava/lang/Object;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    .line 90
    sget-object v0, Lfx/kotlin/delegation/DelegationKt;->$$delegatedProperties:[Lkotlin/reflect/KProperty;

    const/4 v1, 0x0

    aget-object v0, v0, v1

    const/4 v1, 0x0

    invoke-interface {p0, v1, v0}, Lkotlin/properties/ReadWriteProperty;->getValue(Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    return v0
.end method

.method private static final localDelegate$lambda$4(Lkotlin/properties/ReadWriteProperty;I)V
    .registers 5
    .param p0, "$observedLocal$delegate"    # Lkotlin/properties/ReadWriteProperty;
    .param p1, "<set-?>"    # I
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/properties/ReadWriteProperty<",
            "Ljava/lang/Object;",
            "Ljava/lang/Integer;",
            ">;I)V"
        }
    .end annotation

    .line 90
    sget-object v0, Lfx/kotlin/delegation/DelegationKt;->$$delegatedProperties:[Lkotlin/reflect/KProperty;

    const/4 v1, 0x0

    aget-object v0, v0, v1

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    const/4 v2, 0x0

    invoke-interface {p0, v2, v0, v1}, Lkotlin/properties/ReadWriteProperty;->setValue(Ljava/lang/Object;Lkotlin/reflect/KProperty;Ljava/lang/Object;)V

    return-void
.end method

.method public static final main()V
    .registers 2

    .line 117
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 118
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->main()V

    return-void
.end method

.method static final topLazy_delegate$lambda$0()Ljava/util/List;
    .registers 3

    .line 96
    const/4 v0, 0x1

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    const/4 v1, 0x2

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    const/4 v2, 0x3

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    filled-new-array {v0, v1, v2}, [Ljava/lang/Integer;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    return-object v0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 21

    .line 99
    new-instance v0, Lfx/kotlin/delegation/CountingStore;

    new-instance v1, Lfx/kotlin/delegation/MapStore;

    invoke-direct {v1}, Lfx/kotlin/delegation/MapStore;-><init>()V

    check-cast v1, Lfx/kotlin/delegation/Store;

    invoke-direct {v0, v1}, Lfx/kotlin/delegation/CountingStore;-><init>(Lfx/kotlin/delegation/Store;)V

    .line 100
    .local v0, "store":Lfx/kotlin/delegation/CountingStore;
    const-string v1, "a"

    const/4 v2, 0x1

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/delegation/CountingStore;->put(Ljava/lang/String;I)V

    .line 101
    const-string v3, "b"

    const/4 v4, 0x2

    invoke-virtual {v0, v3, v4}, Lfx/kotlin/delegation/CountingStore;->put(Ljava/lang/String;I)V

    .line 102
    new-instance v3, Lfx/kotlin/delegation/Config;

    new-array v5, v4, [Lkotlin/Pair;

    const-string v6, "name"

    const-string v7, "svc"

    invoke-static {v6, v7}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v6

    const/4 v7, 0x0

    aput-object v6, v5, v7

    const/16 v6, 0x1f90

    invoke-static {v6}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v6

    const-string v7, "port"

    invoke-static {v7, v6}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v6

    aput-object v6, v5, v2

    invoke-static {v5}, Lkotlin/collections/MapsKt;->mapOf([Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v2

    invoke-direct {v3, v2}, Lfx/kotlin/delegation/Config;-><init>(Ljava/util/Map;)V

    .line 103
    .local v3, "cfg":Lfx/kotlin/delegation/Config;
    const/4 v2, 0x3

    invoke-virtual {v3, v2}, Lfx/kotlin/delegation/Config;->setObserved(I)V

    .line 104
    const/4 v2, -0x1

    invoke-virtual {v3, v2}, Lfx/kotlin/delegation/Config;->setVetoed(I)V

    .line 105
    invoke-virtual {v3, v4}, Lfx/kotlin/delegation/Config;->setVetoed(I)V

    .line 106
    const-string v2, "set"

    invoke-virtual {v3, v2}, Lfx/kotlin/delegation/Config;->setLate(Ljava/lang/String;)V

    .line 107
    const-wide/high16 v4, 0x4004000000000000L    # 2.5

    invoke-virtual {v3, v4, v5}, Lfx/kotlin/delegation/Config;->setLevel(D)V

    .line 108
    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getLevel()D

    move-result-wide v4

    .line 109
    .local v4, "level":D
    new-instance v2, Lfx/kotlin/delegation/Renamed;

    invoke-direct {v2}, Lfx/kotlin/delegation/Renamed;-><init>()V

    .line 111
    .local v2, "r":Lfx/kotlin/delegation/Renamed;
    const-string v6, "renamed"

    invoke-virtual {v2, v6}, Lfx/kotlin/delegation/Renamed;->setOldName(Ljava/lang/String;)V

    .line 112
    invoke-virtual {v0}, Lfx/kotlin/delegation/CountingStore;->getSize()I

    move-result v6

    invoke-virtual {v0, v1}, Lfx/kotlin/delegation/CountingStore;->get(Ljava/lang/String;)Ljava/lang/Integer;

    move-result-object v1

    invoke-virtual {v0}, Lfx/kotlin/delegation/CountingStore;->getPuts()I

    move-result v7

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getLazyValue()Ljava/lang/String;

    move-result-object v8

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getLazyUnsafe()I

    move-result v9

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getHistory()Ljava/lang/String;

    move-result-object v10

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getVetoed()I

    move-result v11

    .line 113
    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getLate()Ljava/lang/String;

    move-result-object v12

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getLogged()Lfx/kotlin/delegation/Logged;

    move-result-object v13

    invoke-virtual {v13}, Lfx/kotlin/delegation/Logged;->getLog()Ljava/lang/StringBuilder;

    move-result-object v13

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getFixed()I

    move-result v14

    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getName()Ljava/lang/String;

    move-result-object v15

    move-object/from16 v16, v0

    .end local v0    # "store":Lfx/kotlin/delegation/CountingStore;
    .local v16, "store":Lfx/kotlin/delegation/CountingStore;
    invoke-virtual {v3}, Lfx/kotlin/delegation/Config;->getPort()I

    move-result v0

    move-object/from16 v17, v2

    .end local v2    # "r":Lfx/kotlin/delegation/Renamed;
    .local v17, "r":Lfx/kotlin/delegation/Renamed;
    invoke-virtual/range {v17 .. v17}, Lfx/kotlin/delegation/Renamed;->getNewName()Ljava/lang/String;

    move-result-object v2

    move-object/from16 v18, v3

    .end local v3    # "cfg":Lfx/kotlin/delegation/Config;
    .local v18, "cfg":Lfx/kotlin/delegation/Config;
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->localDelegate()I

    move-result v3

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->getTopLazy()Ljava/util/List;

    move-result-object v19

    move/from16 v20, v3

    invoke-interface/range {v19 .. v19}, Ljava/util/List;->size()I

    move-result v3

    move/from16 v19, v3

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v4, v5}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move/from16 v1, v20

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    move/from16 v1, v19

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 112
    return-object v0
.end method
