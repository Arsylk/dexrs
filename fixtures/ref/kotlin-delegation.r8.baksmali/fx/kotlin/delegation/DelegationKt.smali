.class public final Lfx/kotlin/delegation/DelegationKt;
.super Ljava/lang/Object;
.source "SourceFile"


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
.method public static synthetic $r8$lambda$63gEp75h-7OncB9Iswie155R0_g()Ljava/util/List;
    .registers 1

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->topLazy_delegate$lambda$0()Ljava/util/List;

    move-result-object v0

    return-object v0
.end method

.method public static synthetic $r8$lambda$KAm_NmIPg5eK-AKG437HI-nCQTg()I
    .registers 1

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$0()I

    move-result v0

    return v0
.end method

.method public static synthetic $r8$lambda$VZU4TIpecldrTIfjw6QklX0sIuc(Ljava/lang/Object;Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;
    .registers 3

    invoke-static {p0, p1, p2}, Lfx/kotlin/delegation/DelegationKt;->constant$lambda$0(Ljava/lang/Object;Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method static constructor <clinit>()V
    .registers 5

    new-instance v0, Lkotlin/jvm/internal/MutablePropertyReference0Impl;

    const-class v1, Lfx/kotlin/delegation/DelegationKt;

    const-string v2, "observedLocal"

    const-string v3, "<v#1>"

    const/4 v4, 0x1

    invoke-direct {v0, v1, v2, v3, v4}, Lkotlin/jvm/internal/MutablePropertyReference0Impl;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    new-array v1, v4, [Lkotlin/reflect/KProperty;

    const/4 v2, 0x0

    aput-object v0, v1, v2

    sput-object v1, Lfx/kotlin/delegation/DelegationKt;->$$delegatedProperties:[Lkotlin/reflect/KProperty;

    new-instance v0, Lfx/kotlin/delegation/Config$0;

    const/4 v1, 0x3

    invoke-direct {v0, v1}, Lfx/kotlin/delegation/Config$0;-><init>(B)V

    invoke-static {v0}, Lkotlin/LazyKt;->lazy(Lkotlin/jvm/functions/Function0;)Lkotlin/Lazy;

    move-result-object v0

    sput-object v0, Lfx/kotlin/delegation/DelegationKt;->topLazy$delegate:Lkotlin/Lazy;

    return-void
.end method

.method public static final constant(Ljava/lang/Object;)Lkotlin/properties/ReadOnlyProperty;
    .registers 2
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

.method private static final constant$lambda$0(Ljava/lang/Object;Ljava/lang/Object;Lkotlin/reflect/KProperty;)Ljava/lang/Object;
    .registers 3

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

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
    .registers 4

    .line 89
    new-instance v0, Lfx/kotlin/delegation/Config$0;

    const/4 v1, 0x2

    invoke-direct {v0, v1}, Lfx/kotlin/delegation/Config$0;-><init>(B)V

    invoke-static {v0}, Lkotlin/LazyKt;->lazy(Lkotlin/jvm/functions/Function0;)Lkotlin/Lazy;

    move-result-object v0

    .line 90
    sget-object v1, Lkotlin/properties/Delegates;->INSTANCE:Lkotlin/properties/Delegates;

    const/4 v1, 0x1

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    .line 120
    new-instance v3, Lfx/kotlin/delegation/DelegationKt$localDelegate$$inlined$observable$1;

    invoke-direct {v3, v2}, Lfx/kotlin/delegation/DelegationKt$localDelegate$$inlined$observable$1;-><init>(Ljava/lang/Object;)V

    .line 91
    invoke-static {v0}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$1(Lkotlin/Lazy;)I

    move-result v0

    add-int/2addr v0, v1

    invoke-static {v3, v0}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$4(Lkotlin/properties/ReadWriteProperty;I)V

    .line 92
    invoke-static {v3}, Lfx/kotlin/delegation/DelegationKt;->localDelegate$lambda$3(Lkotlin/properties/ReadWriteProperty;)I

    move-result v0

    return v0
.end method

.method private static final localDelegate$lambda$0()I
    .registers 1

    const/4 v0, 0x5

    return v0
.end method

.method private static final localDelegate$lambda$1(Lkotlin/Lazy;)I
    .registers 1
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

    move-result-object p0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0
.end method

.method private static final localDelegate$lambda$3(Lkotlin/properties/ReadWriteProperty;)I
    .registers 3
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

    move-result-object p0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0
.end method

.method private static final localDelegate$lambda$4(Lkotlin/properties/ReadWriteProperty;I)V
    .registers 4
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

    move-result-object p1

    const/4 v1, 0x0

    invoke-interface {p0, v1, v0, p1}, Lkotlin/properties/ReadWriteProperty;->setValue(Ljava/lang/Object;Lkotlin/reflect/KProperty;Ljava/lang/Object;)V

    return-void
.end method

.method public static final main()V
    .registers 2

    .line 117
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->main()V

    return-void
.end method

.method private static final topLazy_delegate$lambda$0()Ljava/util/List;
    .registers 3

    const/4 v0, 0x1

    .line 96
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
    .registers 18

    .line 99
    new-instance v0, Lfx/kotlin/delegation/CountingStore;

    new-instance v1, Lfx/kotlin/delegation/MapStore;

    invoke-direct {v1}, Lfx/kotlin/delegation/MapStore;-><init>()V

    invoke-direct {v0, v1}, Lfx/kotlin/delegation/CountingStore;-><init>(Lfx/kotlin/delegation/Store;)V

    const/4 v1, 0x1

    .line 100
    const-string v2, "a"

    invoke-virtual {v0, v2, v1}, Lfx/kotlin/delegation/CountingStore;->put(Ljava/lang/String;I)V

    .line 101
    const-string v1, "b"

    const/4 v3, 0x2

    invoke-virtual {v0, v1, v3}, Lfx/kotlin/delegation/CountingStore;->put(Ljava/lang/String;I)V

    .line 102
    new-instance v1, Lfx/kotlin/delegation/Config;

    const-string v4, "name"

    const-string v5, "svc"

    invoke-static {v4, v5}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v4

    const/16 v5, 0x1f90

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    const-string v6, "port"

    invoke-static {v6, v5}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v5

    filled-new-array {v4, v5}, [Lkotlin/Pair;

    move-result-object v4

    invoke-static {v4}, Lkotlin/collections/MapsKt;->mapOf([Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v4

    invoke-direct {v1, v4}, Lfx/kotlin/delegation/Config;-><init>(Ljava/util/Map;)V

    const/4 v4, 0x3

    .line 103
    invoke-virtual {v1, v4}, Lfx/kotlin/delegation/Config;->setObserved(I)V

    const/4 v4, -0x1

    .line 104
    invoke-virtual {v1, v4}, Lfx/kotlin/delegation/Config;->setVetoed(I)V

    .line 105
    invoke-virtual {v1, v3}, Lfx/kotlin/delegation/Config;->setVetoed(I)V

    .line 106
    const-string v3, "set"

    invoke-virtual {v1, v3}, Lfx/kotlin/delegation/Config;->setLate(Ljava/lang/String;)V

    const-wide/high16 v3, 0x4004000000000000L    # 2.5

    .line 107
    invoke-virtual {v1, v3, v4}, Lfx/kotlin/delegation/Config;->setLevel(D)V

    .line 108
    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getLevel()D

    move-result-wide v3

    .line 109
    new-instance v5, Lfx/kotlin/delegation/Renamed;

    invoke-direct {v5}, Lfx/kotlin/delegation/Renamed;-><init>()V

    .line 111
    const-string v6, "renamed"

    invoke-virtual {v5, v6}, Lfx/kotlin/delegation/Renamed;->setOldName(Ljava/lang/String;)V

    .line 112
    invoke-virtual {v0}, Lfx/kotlin/delegation/CountingStore;->getSize()I

    move-result v6

    invoke-virtual {v0, v2}, Lfx/kotlin/delegation/CountingStore;->get(Ljava/lang/String;)Ljava/lang/Integer;

    move-result-object v2

    invoke-virtual {v0}, Lfx/kotlin/delegation/CountingStore;->getPuts()I

    move-result v0

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getLazyValue()Ljava/lang/String;

    move-result-object v7

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getLazyUnsafe()I

    move-result v8

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getHistory()Ljava/lang/String;

    move-result-object v9

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getVetoed()I

    move-result v10

    .line 113
    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getLate()Ljava/lang/String;

    move-result-object v11

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getLogged()Lfx/kotlin/delegation/Logged;

    move-result-object v12

    invoke-virtual {v12}, Lfx/kotlin/delegation/Logged;->getLog()Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getFixed()I

    move-result v13

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getName()Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v1}, Lfx/kotlin/delegation/Config;->getPort()I

    move-result v1

    invoke-virtual {v5}, Lfx/kotlin/delegation/Renamed;->getNewName()Ljava/lang/String;

    move-result-object v5

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->localDelegate()I

    move-result v15

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->getTopLazy()Ljava/util/List;

    move-result-object v16

    move/from16 v17, v15

    invoke-interface/range {v16 .. v16}, Ljava/util/List;->size()I

    move-result v15

    move/from16 v16, v15

    new-instance v15, Ljava/lang/StringBuilder;

    invoke-direct {v15}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v15, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v3, v4}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move/from16 v0, v17

    invoke-virtual {v15, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move/from16 v0, v16

    invoke-virtual {v15, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v15}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
