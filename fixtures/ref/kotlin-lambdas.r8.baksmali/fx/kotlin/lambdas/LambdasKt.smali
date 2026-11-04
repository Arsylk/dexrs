.class public final Lfx/kotlin/lambdas/LambdasKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nLambdas.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Lambdas.kt\nfx/kotlin/lambdas/LambdasKt\n+ 2 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n+ 3 fake.kt\nkotlin/jvm/internal/FakeKt\n*L\n1#1,117:1\n2199#2,2:118\n777#2:120\n873#2,2:121\n1745#2:123\n1820#2,3:124\n1745#2:128\n1820#2,3:129\n1745#2:132\n1820#2,3:133\n1745#2:136\n1820#2,3:137\n1745#2:140\n1820#2,3:141\n1745#2:144\n1820#2,3:145\n296#2,2:148\n2199#2,2:150\n1#3:127\n*S KotlinDebug\n*F\n+ 1 Lambdas.kt\nfx/kotlin/lambdas/LambdasKt\n*L\n33#1:118,2\n64#1:120\n64#1:121,2\n65#1:123\n65#1:124,3\n66#1:128\n66#1:129,3\n67#1:132\n67#1:133,3\n68#1:136\n68#1:137,3\n69#1:140\n69#1:141,3\n70#1:144\n70#1:145,3\n80#1:148,2\n84#1:150,2\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000l\n\u0000\n\u0002\u0018\u0002\n\u0002\u0010\u0008\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u0002\n\u0002\u0008\u000c\n\u0002\u0010\t\n\u0000\n\u0002\u0010 \n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u0015\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0010\u000b\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0008\u0008\u001a\"\u0010\u0013\u001a\u00020\u00022\u0006\u0010\u0014\u001a\u00020\u00022\u0012\u0010\u0015\u001a\u000e\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u0001\u001a0\u0010\u0016\u001a\u00020\u00022\u0006\u0010\u0017\u001a\u00020\u00022\u0006\u0010\u0018\u001a\u00020\u00022\u0018\u0010\u0019\u001a\u0014\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u0006\u001a\u000c\u0010\u001a\u001a\u0008\u0012\u0004\u0012\u00020\u00020\n\u001a\u0014\u0010\u001b\u001a\u00020\u001c2\u000c\u0010\u001d\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u001e\u001a\u000e\u0010\u001f\u001a\u00020 2\u0006\u0010!\u001a\u00020\u000b\u001a\u0014\u0010\"\u001a\u0008\u0012\u0004\u0012\u00020\u00020#2\u0006\u0010$\u001a\u00020\u0002\u001a\u0014\u0010%\u001a\u00020&2\u000c\u0010\'\u001a\u0008\u0012\u0004\u0012\u00020\u000f0\n\u001a\u001a\u0010(\u001a\u0008\u0012\u0004\u0012\u00020\u000b0\u001e2\u000c\u0010\u001d\u001a\u0008\u0012\u0004\u0012\u00020\u000b0\u001e\u001a\u0016\u0010)\u001a\u00020*2\u0006\u0010\u001d\u001a\u00020*2\u0006\u0010+\u001a\u00020,\u001a\u000e\u0010-\u001a\u00020*2\u0006\u0010\u001d\u001a\u00020*\u001a\u000e\u0010.\u001a\u00020/2\u0006\u0010\u0014\u001a\u00020\u0002\u001a\n\u00100\u001a\u00020\u000b*\u00020\u000b\u001a\u001c\u00101\u001a\u00020\u000b2\u000c\u0010\u001d\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u001e2\u0006\u00102\u001a\u000203\u001a\u0006\u00104\u001a\u00020\u000b\u001a&\u00105\u001a\u001a\u0012\u0004\u0012\u00020\u0002\u0012\u0010\u0012\u000e\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u00010\u00012\u0006\u0010\u0017\u001a\u00020\u0002\u001a\u0014\u00106\u001a\u00020\u00022\u000c\u0010\u001d\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u001e\u001a\u0014\u00107\u001a\u00020\u00022\u000c\u0010\u001d\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u001e\u001a\u0006\u0010:\u001a\u00020\u000b\u001a\u0006\u0010;\u001a\u00020\u000f\"\u001d\u0010\u0000\u001a\u000e\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0003\u0010\u0004\"#\u0010\u0005\u001a\u0014\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u0006\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0007\u0010\u0008\"\u0017\u0010\t\u001a\u0008\u0012\u0004\u0012\u00020\u000b0\n\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u000c\u0010\r\"\u001d\u0010\u000e\u001a\u000e\u0012\u0004\u0012\u00020\u000b\u0012\u0004\u0012\u00020\u000f0\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0010\u0010\u0004\"\u001f\u0010\u0011\u001a\u0010\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u0002\u0018\u00010\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0012\u0010\u0004\"\u001d\u00108\u001a\u000e\u0012\u0004\u0012\u00020\u0002\u0012\u0004\u0012\u00020\u00020\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u00089\u0010\u0004"
    }
    d2 = {
        "square",
        "Lkotlin/Function1;",
        "",
        "getSquare",
        "()Lkotlin/jvm/functions/Function1;",
        "add",
        "Lkotlin/Function2;",
        "getAdd",
        "()Lkotlin/jvm/functions/Function2;",
        "noArgs",
        "Lkotlin/Function0;",
        "",
        "getNoArgs",
        "()Lkotlin/jvm/functions/Function0;",
        "unitLambda",
        "",
        "getUnitLambda",
        "nullableFn",
        "getNullableFn",
        "applyTwice",
        "x",
        "f",
        "combine",
        "a",
        "b",
        "op",
        "counterClosure",
        "accumulate",
        "",
        "xs",
        "",
        "runnable",
        "Ljava/lang/Runnable;",
        "name",
        "callable",
        "Ljava/util/concurrent/Callable;",
        "v",
        "runLater",
        "Ljava/lang/Thread;",
        "block",
        "sortedByLength",
        "transformAll",
        "",
        "t",
        "Lfx/kotlin/lambdas/Transformer;",
        "useTransformer",
        "isEven",
        "",
        "exclaim",
        "references",
        "s",
        "Lfx/kotlin/lambdas/Scaler;",
        "withReceiver",
        "curried",
        "firstBig",
        "labeled",
        "anon",
        "getAnon",
        "useAll",
        "main"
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
.field private static final add:Lkotlin/jvm/functions/Function2;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function2<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field private static final anon:Lkotlin/jvm/functions/Function1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field private static final noArgs:Lkotlin/jvm/functions/Function0;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function0<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
.end field

.field private static final nullableFn:Lkotlin/jvm/functions/Function1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field private static final square:Lkotlin/jvm/functions/Function1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field private static final unitLambda:Lkotlin/jvm/functions/Function1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/String;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation
.end field


# direct methods
.method public static synthetic $r8$lambda$-S23MTejE6qNLVpuFqqG7jv5dbc(Ljava/lang/String;Ljava/lang/String;)I
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/LambdasKt;->sortedByLength$lambda$0(Ljava/lang/String;Ljava/lang/String;)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$Aef5fv43pWXLKNiP0QZkt3Zw6gg(II)Lkotlin/jvm/functions/Function1;
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/LambdasKt;->curried$lambda$0(II)Lkotlin/jvm/functions/Function1;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$HG0Di_NvtleCPfGNP37vmp8kWwA(I)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->useTransformer$lambda$0(I)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$I9MFSVsZxcREvUJUbp9ssFOqH84()Lkotlin/Unit;
    .registers 1

    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->useAll$lambda$0()Lkotlin/Unit;

    move-result-object v0

    return-object v0
.end method

.method public static synthetic $r8$lambda$KwTs3xzfc4qeEFc0nx4fM3tuyYw(Lkotlin/jvm/functions/Function0;)V
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->runLater$lambda$0(Lkotlin/jvm/functions/Function0;)V

    return-void
.end method

.method public static synthetic $r8$lambda$Lg5duklkHm_to_m-xJNT6bi6y9c(Ljava/lang/String;)V
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->runnable$lambda$0(Ljava/lang/String;)V

    return-void
.end method

.method public static synthetic $r8$lambda$OyInQQnzi_FEYxGjo2LIx2HdH_4(I)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->square$lambda$0(I)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$RpUCm9fsdoP0LZum4BXFnDVhfMo(Lkotlin/jvm/internal/Ref$IntRef;)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->counterClosure$lambda$0(Lkotlin/jvm/internal/Ref$IntRef;)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$TehjyVZH1eWgoev5ls-6cLC4NI8(I)Ljava/lang/Integer;
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->callable$lambda$0(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$Z4P5JAHHJefK12R7twselDzbfwA(I)I
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->anon$lambda$0(I)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$lX0QqAbMzweK4qPRijjrvvWnbnM(Ljava/lang/String;)Lkotlin/Unit;
    .registers 1

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->unitLambda$lambda$0(Ljava/lang/String;)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$pzMqk-_6Yhjr9pH_igS-u6orTMA(II)I
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/LambdasKt;->add$lambda$0(II)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$qJZoEK_GGU4k0VvqxwhAk7f8AwI(III)I
    .registers 3

    invoke-static {p0, p1, p2}, Lfx/kotlin/lambdas/LambdasKt;->curried$lambda$0$0(III)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$uO0n2XlbmfrW7y6_URSS-Xn2KI8()Ljava/lang/String;
    .registers 1

    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->noArgs$lambda$0()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 2

    .line 11
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$1;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/lambdas/LambdasKt$1;-><init>(B)V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt;->square:Lkotlin/jvm/functions/Function1;

    .line 12
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$2;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt;->add:Lkotlin/jvm/functions/Function2;

    .line 13
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$3;

    invoke-direct {v0, v1}, Lfx/kotlin/lambdas/LambdasKt$3;-><init>(B)V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt;->noArgs:Lkotlin/jvm/functions/Function0;

    .line 14
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$1;

    const/4 v1, 0x1

    invoke-direct {v0, v1}, Lfx/kotlin/lambdas/LambdasKt$1;-><init>(B)V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt;->unitLambda:Lkotlin/jvm/functions/Function1;

    .line 92
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$1;

    const/4 v1, 0x2

    invoke-direct {v0, v1}, Lfx/kotlin/lambdas/LambdasKt$1;-><init>(B)V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt;->anon:Lkotlin/jvm/functions/Function1;

    return-void
.end method

.method public static final accumulate(Ljava/util/List;)J
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;)J"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 118
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    const-wide/16 v0, 0x0

    :goto_0
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_0

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Number;

    invoke-virtual {v2}, Ljava/lang/Number;->intValue()I

    move-result v2

    shl-int/lit8 v2, v2, 0x1

    add-int/lit8 v2, v2, 0x3

    int-to-long v2, v2

    add-long/2addr v0, v2

    goto :goto_0

    :cond_0
    return-wide v0
.end method

.method private static final add$lambda$0(II)I
    .registers 2

    add-int/2addr p0, p1

    return p0
.end method

.method private static final anon$lambda$0(I)I
    .registers 1

    add-int/lit8 p0, p0, 0x1

    return p0
.end method

.method public static final applyTwice(ILkotlin/jvm/functions/Function1;)I
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lkotlin/jvm/functions/Function1<",
            "-",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 18
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    invoke-interface {p1, p0}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    invoke-interface {p1, p0}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0
.end method

.method public static final callable(I)Ljava/util/concurrent/Callable;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Ljava/util/concurrent/Callable<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 40
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$7;

    invoke-direct {v0, p0}, Lfx/kotlin/lambdas/LambdasKt$7;-><init>(I)V

    return-object v0
.end method

.method private static final callable$lambda$0(I)Ljava/lang/Integer;
    .registers 1

    shl-int/lit8 p0, p0, 0x1

    .line 40
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public static final combine(IILkotlin/jvm/functions/Function2;)I
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(II",
            "Lkotlin/jvm/functions/Function2<",
            "-",
            "Ljava/lang/Integer;",
            "-",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 20
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    invoke-interface {p2, p0, p1}, Lkotlin/jvm/functions/Function2;->invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0
.end method

.method public static final counterClosure()Lkotlin/jvm/functions/Function0;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function0<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 24
    new-instance v0, Lkotlin/jvm/internal/Ref$IntRef;

    invoke-direct {v0}, Lkotlin/jvm/internal/Ref$IntRef;-><init>()V

    .line 25
    new-instance v1, Lfx/kotlin/lambdas/Holder$0;

    const/4 v2, 0x1

    invoke-direct {v1, v0, v2}, Lfx/kotlin/lambdas/Holder$0;-><init>(Ljava/lang/Object;B)V

    return-object v1
.end method

.method private static final counterClosure$lambda$0(Lkotlin/jvm/internal/Ref$IntRef;)I
    .registers 2

    .line 25
    iget v0, p0, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    return v0
.end method

.method public static final curried(I)Lkotlin/jvm/functions/Function1;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;>;"
        }
    .end annotation

    .line 77
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$12;

    invoke-direct {v0, p0}, Lfx/kotlin/lambdas/LambdasKt$12;-><init>(I)V

    return-object v0
.end method

.method private static final curried$lambda$0(II)Lkotlin/jvm/functions/Function1;
    .registers 3

    .line 77
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$13;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/lambdas/LambdasKt$13;-><init>(II)V

    return-object v0
.end method

.method private static final curried$lambda$0$0(III)I
    .registers 3

    add-int/2addr p0, p1

    add-int/2addr p0, p2

    return p0
.end method

.method public static final exclaim(Ljava/lang/String;)Ljava/lang/String;
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 61
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, "!"

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final firstBig(Ljava/util/List;)I
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 148
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    :cond_0
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v0

    if-eqz v0, :cond_1

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v0

    move-object v1, v0

    check-cast v1, Ljava/lang/Number;

    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    move-result v1

    const/16 v2, 0xa

    if-le v1, v2, :cond_0

    goto :goto_0

    :cond_1
    const/4 v0, 0x0

    .line 80
    :goto_0
    check-cast v0, Ljava/lang/Integer;

    if-eqz v0, :cond_2

    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    return p0

    :cond_2
    const/4 p0, -0x1

    return p0
.end method

.method public static final getAdd()Lkotlin/jvm/functions/Function2;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function2<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 12
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->add:Lkotlin/jvm/functions/Function2;

    return-object v0
.end method

.method public static final getAnon()Lkotlin/jvm/functions/Function1;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 92
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->anon:Lkotlin/jvm/functions/Function1;

    return-object v0
.end method

.method public static final getNoArgs()Lkotlin/jvm/functions/Function0;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function0<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 13
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->noArgs:Lkotlin/jvm/functions/Function0;

    return-object v0
.end method

.method public static final getNullableFn()Lkotlin/jvm/functions/Function1;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 15
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->nullableFn:Lkotlin/jvm/functions/Function1;

    return-object v0
.end method

.method public static final getSquare()Lkotlin/jvm/functions/Function1;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/Integer;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 11
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->square:Lkotlin/jvm/functions/Function1;

    return-object v0
.end method

.method public static final getUnitLambda()Lkotlin/jvm/functions/Function1;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function1<",
            "Ljava/lang/String;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    .line 14
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->unitLambda:Lkotlin/jvm/functions/Function1;

    return-object v0
.end method

.method public static final isEven(I)Z
    .registers 1

    .line 54
    rem-int/lit8 p0, p0, 0x2

    if-nez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static final labeled(Ljava/util/List;)I
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 150
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    const/4 v0, 0x0

    :cond_0
    :goto_0
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v1

    if-eqz v1, :cond_1

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Number;

    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    move-result v1

    if-ltz v1, :cond_0

    add-int/2addr v0, v1

    goto :goto_0

    :cond_1
    return v0
.end method

.method public static final main()V
    .registers 2

    .line 115
    sget-object v0, Lfx/kotlin/lambdas/LambdasKt;->unitLambda:Lkotlin/jvm/functions/Function1;

    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->useAll()Ljava/lang/String;

    move-result-object v1

    invoke-interface {v0, v1}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->main()V

    return-void
.end method

.method private static final noArgs$lambda$0()Ljava/lang/String;
    .registers 1

    .line 13
    const-string v0, "none"

    return-object v0
.end method

.method public static final references(Ljava/util/List;Lfx/kotlin/lambdas/Scaler;)Ljava/lang/String;
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;",
            "Lfx/kotlin/lambdas/Scaler;",
            ")",
            "Ljava/lang/String;"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 120
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 121
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :cond_0
    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_1

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    move-object v3, v2

    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    .line 64
    invoke-static {v3}, Lfx/kotlin/lambdas/LambdasKt;->isEven(I)Z

    move-result v3

    if-eqz v3, :cond_0

    .line 121
    invoke-virtual {v0, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 123
    :cond_1
    new-instance v1, Ljava/util/ArrayList;

    const/16 v2, 0xa

    invoke-static {p0, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v3

    invoke-direct {v1, v3}, Ljava/util/ArrayList;-><init>(I)V

    .line 124
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v3

    :goto_1
    invoke-interface {v3}, Ljava/util/Iterator;->hasNext()Z

    move-result v4

    if-eqz v4, :cond_2

    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v4

    .line 125
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v4

    .line 65
    invoke-virtual {p1, v4}, Lfx/kotlin/lambdas/Scaler;->scale(I)I

    move-result v4

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    .line 125
    invoke-virtual {v1, v4}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_1

    .line 66
    :cond_2
    sget-object v3, Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;->INSTANCE:Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;

    .line 128
    new-instance v4, Ljava/util/ArrayList;

    invoke-static {p0, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v5

    invoke-direct {v4, v5}, Ljava/util/ArrayList;-><init>(I)V

    .line 129
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    :goto_2
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v5

    if-eqz v5, :cond_3

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    .line 130
    check-cast v5, Ljava/lang/Integer;

    invoke-virtual {v5}, Ljava/lang/Integer;->intValue()I

    move-result v5

    invoke-static {v3, p1, v5}, Lfx/kotlin/lambdas/LambdasKt;->references$lambda$0$0(Lkotlin/reflect/KFunction;Lfx/kotlin/lambdas/Scaler;I)I

    move-result v5

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-virtual {v4, v5}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_2

    :cond_3
    const/4 p0, 0x1

    .line 67
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    const/4 p1, 0x2

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    filled-new-array {p0, p1}, [Ljava/lang/Integer;

    move-result-object p0

    invoke-static {p0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object p0

    .line 132
    new-instance p1, Ljava/util/ArrayList;

    invoke-static {p0, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v3

    invoke-direct {p1, v3}, Ljava/util/ArrayList;-><init>(I)V

    .line 133
    invoke-interface {p0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p0

    :goto_3
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    move-result v3

    if-eqz v3, :cond_4

    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v3

    .line 134
    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    .line 67
    new-instance v5, Lfx/kotlin/lambdas/Scaler;

    invoke-direct {v5, v3}, Lfx/kotlin/lambdas/Scaler;-><init>(I)V

    .line 134
    invoke-virtual {p1, v5}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_3

    .line 136
    :cond_4
    new-instance p0, Ljava/util/ArrayList;

    invoke-static {p1, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v3

    invoke-direct {p0, v3}, Ljava/util/ArrayList;-><init>(I)V

    .line 137
    invoke-virtual {p1}, Ljava/util/ArrayList;->size()I

    move-result v3

    const/4 v5, 0x0

    :goto_4
    if-ge v5, v3, :cond_5

    invoke-virtual {p1, v5}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v6

    add-int/lit8 v5, v5, 0x1

    .line 138
    check-cast v6, Lfx/kotlin/lambdas/Scaler;

    .line 68
    invoke-virtual {v6}, Lfx/kotlin/lambdas/Scaler;->getLabel()Ljava/lang/String;

    move-result-object v6

    .line 138
    invoke-virtual {p0, v6}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_4

    .line 69
    :cond_5
    const-string p1, "a"

    invoke-static {p1}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object p1

    .line 140
    new-instance v3, Ljava/util/ArrayList;

    invoke-static {p1, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v5

    invoke-direct {v3, v5}, Ljava/util/ArrayList;-><init>(I)V

    .line 141
    invoke-interface {p1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p1

    :goto_5
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    move-result v5

    if-eqz v5, :cond_6

    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    .line 142
    check-cast v5, Ljava/lang/String;

    .line 69
    invoke-static {v5}, Lfx/kotlin/lambdas/LambdasKt;->exclaim(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v5

    .line 142
    invoke-virtual {v3, v5}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_5

    .line 70
    :cond_6
    const-string p1, "ab"

    invoke-static {p1}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object p1

    .line 144
    new-instance v5, Ljava/util/ArrayList;

    invoke-static {p1, v2}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v2

    invoke-direct {v5, v2}, Ljava/util/ArrayList;-><init>(I)V

    .line 145
    invoke-interface {p1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object p1

    :goto_6
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_7

    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    .line 146
    check-cast v2, Ljava/lang/String;

    .line 70
    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v2

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    .line 146
    invoke-virtual {v5, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_6

    .line 71
    :cond_7
    new-instance p1, Ljava/lang/StringBuilder;

    invoke-direct {p1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method private static final references$lambda$0$0(Lkotlin/reflect/KFunction;Lfx/kotlin/lambdas/Scaler;I)I
    .registers 3

    .line 66
    check-cast p0, Lkotlin/jvm/functions/Function2;

    invoke-static {p2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p2

    invoke-interface {p0, p1, p2}, Lkotlin/jvm/functions/Function2;->invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0
.end method

.method public static final runLater(Lkotlin/jvm/functions/Function0;)Ljava/lang/Thread;
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/jvm/functions/Function0<",
            "Lkotlin/Unit;",
            ">;)",
            "Ljava/lang/Thread;"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 43
    new-instance v0, Ljava/lang/Thread;

    new-instance v1, Lfx/kotlin/lambdas/LambdasKt$6;

    const/4 v2, 0x0

    invoke-direct {v1, p0, v2}, Lfx/kotlin/lambdas/LambdasKt$6;-><init>(Ljava/lang/Object;B)V

    invoke-direct {v0, v1}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V

    return-object v0
.end method

.method private static final runLater$lambda$0(Lkotlin/jvm/functions/Function0;)V
    .registers 1

    .line 43
    invoke-interface {p0}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    return-void
.end method

.method public static final runnable(Ljava/lang/String;)Ljava/lang/Runnable;
    .registers 3

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 38
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$6;

    const/4 v1, 0x1

    invoke-direct {v0, p0, v1}, Lfx/kotlin/lambdas/LambdasKt$6;-><init>(Ljava/lang/Object;B)V

    return-object v0
.end method

.method private static final runnable$lambda$0(Ljava/lang/String;)V
    .registers 2

    .line 38
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    return-void
.end method

.method public static final sortedByLength(Ljava/util/List;)Ljava/util/List;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 46
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$11;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    invoke-static {p0, v0}, Lkotlin/collections/CollectionsKt;->sortedWith(Ljava/lang/Iterable;Ljava/util/Comparator;)Ljava/util/List;

    move-result-object p0

    return-object p0
.end method

.method private static final sortedByLength$lambda$0(Ljava/lang/String;Ljava/lang/String;)I
    .registers 2

    .line 46
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    invoke-virtual {p1}, Ljava/lang/String;->length()I

    move-result p1

    sub-int/2addr p0, p1

    return p0
.end method

.method private static final square$lambda$0(I)I
    .registers 1

    mul-int/2addr p0, p0

    return p0
.end method

.method public static final transformAll([ILfx/kotlin/lambdas/Transformer;)[I
    .registers 6

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 49
    array-length v0, p0

    new-array v1, v0, [I

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v0, :cond_0

    aget v3, p0, v2

    invoke-interface {p1, v3}, Lfx/kotlin/lambdas/Transformer;->transform(I)I

    move-result v3

    aput v3, v1, v2

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_0
    return-object v1
.end method

.method private static final unitLambda$lambda$0(Ljava/lang/String;)Lkotlin/Unit;
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 14
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 23

    .line 101
    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->counterClosure()Lkotlin/jvm/functions/Function0;

    move-result-object v0

    .line 102
    invoke-interface {v0}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    .line 103
    const-string v1, "r"

    invoke-static {v1}, Lfx/kotlin/lambdas/LambdasKt;->runnable(Ljava/lang/String;)Ljava/lang/Runnable;

    move-result-object v1

    .line 104
    invoke-interface {v1}, Ljava/lang/Runnable;->run()V

    .line 105
    new-instance v1, Lfx/kotlin/lambdas/LambdasKt$3;

    const/4 v2, 0x1

    invoke-direct {v1, v2}, Lfx/kotlin/lambdas/LambdasKt$3;-><init>(B)V

    invoke-static {v1}, Lfx/kotlin/lambdas/LambdasKt;->runLater(Lkotlin/jvm/functions/Function0;)Ljava/lang/Thread;

    move-result-object v1

    const/4 v3, 0x3

    .line 107
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    .line 106
    invoke-static {v3}, Lfx/kotlin/lambdas/LambdasKt;->callable(I)Ljava/util/concurrent/Callable;

    move-result-object v5

    invoke-interface {v5}, Ljava/util/concurrent/Callable;->call()Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Ljava/lang/Integer;

    .line 107
    sget-object v6, Lfx/kotlin/lambdas/LambdasKt;->square:Lkotlin/jvm/functions/Function1;

    invoke-interface {v6, v4}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    sget-object v8, Lfx/kotlin/lambdas/LambdasKt;->add:Lkotlin/jvm/functions/Function2;

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v9

    const/4 v10, 0x2

    invoke-static {v10}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v11

    invoke-interface {v8, v9, v11}, Lkotlin/jvm/functions/Function2;->invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v12

    sget-object v13, Lfx/kotlin/lambdas/LambdasKt;->noArgs:Lkotlin/jvm/functions/Function0;

    invoke-interface {v13}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    move-result-object v13

    invoke-static {v10, v6}, Lfx/kotlin/lambdas/LambdasKt;->applyTwice(ILkotlin/jvm/functions/Function1;)I

    move-result v6

    invoke-static {v10, v3, v8}, Lfx/kotlin/lambdas/LambdasKt;->combine(IILkotlin/jvm/functions/Function2;)I

    move-result v3

    invoke-interface {v0}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    move-result-object v0

    .line 108
    filled-new-array {v9, v11}, [Ljava/lang/Integer;

    move-result-object v8

    invoke-static {v8}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v8

    invoke-static {v8}, Lfx/kotlin/lambdas/LambdasKt;->accumulate(Ljava/util/List;)J

    move-result-wide v14

    invoke-virtual {v1}, Ljava/lang/Thread;->getName()Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v1

    const-string v8, "ccc"

    move/from16 v16, v2

    const-string v2, "a"

    filled-new-array {v8, v2}, [Ljava/lang/String;

    move-result-object v2

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v2

    invoke-static {v2}, Lfx/kotlin/lambdas/LambdasKt;->sortedByLength(Ljava/util/List;)Ljava/util/List;

    move-result-object v2

    .line 109
    filled-new-array/range {v16 .. v16}, [I

    move-result-object v8

    invoke-static {v8}, Lfx/kotlin/lambdas/LambdasKt;->useTransformer([I)[I

    move-result-object v8

    invoke-static {v8}, Lkotlin/collections/ArraysKt;->sum([I)I

    move-result v8

    filled-new-array {v9, v11, v4}, [Ljava/lang/Integer;

    move-result-object v17

    move/from16 v18, v8

    invoke-static/range {v17 .. v17}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v8

    move-object/from16 v17, v2

    new-instance v2, Lfx/kotlin/lambdas/Scaler;

    invoke-direct {v2, v10}, Lfx/kotlin/lambdas/Scaler;-><init>(I)V

    invoke-static {v8, v2}, Lfx/kotlin/lambdas/LambdasKt;->references(Ljava/util/List;Lfx/kotlin/lambdas/Scaler;)Ljava/lang/String;

    move-result-object v2

    invoke-static {}, Lfx/kotlin/lambdas/LambdasKt;->withReceiver()Ljava/lang/String;

    move-result-object v8

    .line 110
    invoke-static/range {v16 .. v16}, Lfx/kotlin/lambdas/LambdasKt;->curried(I)Lkotlin/jvm/functions/Function1;

    move-result-object v10

    invoke-interface {v10, v11}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    check-cast v10, Lkotlin/jvm/functions/Function1;

    invoke-interface {v10, v4}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v10

    const/16 v19, 0x14

    move-object/from16 v20, v10

    invoke-static/range {v19 .. v19}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    filled-new-array {v9, v10}, [Ljava/lang/Integer;

    move-result-object v10

    invoke-static {v10}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v10

    invoke-static {v10}, Lfx/kotlin/lambdas/LambdasKt;->firstBig(Ljava/util/List;)I

    move-result v10

    const/16 v19, -0x1

    move/from16 v21, v10

    invoke-static/range {v19 .. v19}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    filled-new-array {v10, v11}, [Ljava/lang/Integer;

    move-result-object v10

    invoke-static {v10}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v10

    invoke-static {v10}, Lfx/kotlin/lambdas/LambdasKt;->labeled(Ljava/util/List;)I

    move-result v10

    sget-object v11, Lfx/kotlin/lambdas/LambdasKt;->anon:Lkotlin/jvm/functions/Function1;

    invoke-interface {v11, v9}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v11

    move-object/from16 v19, v11

    new-instance v11, Lfx/kotlin/lambdas/Holder;

    move/from16 v22, v10

    move/from16 v10, v16

    invoke-direct {v11, v10}, Lfx/kotlin/lambdas/Holder;-><init>(I)V

    invoke-virtual {v11}, Lfx/kotlin/lambdas/Holder;->maker()Lkotlin/jvm/functions/Function0;

    move-result-object v10

    invoke-interface {v10}, Lkotlin/jvm/functions/Function0;->invoke()Ljava/lang/Object;

    move-result-object v10

    .line 111
    new-instance v11, Lfx/kotlin/lambdas/Holder;

    move-object/from16 v16, v10

    const/4 v10, 0x2

    invoke-direct {v11, v10}, Lfx/kotlin/lambdas/Holder;-><init>(I)V

    invoke-virtual {v11}, Lfx/kotlin/lambdas/Holder;->inc()Lkotlin/jvm/functions/Function1;

    move-result-object v10

    invoke-interface {v10, v4}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v4

    sget-object v10, Lfx/kotlin/lambdas/LambdasKt;->nullableFn:Lkotlin/jvm/functions/Function1;

    if-eqz v10, :cond_0

    invoke-interface {v10, v9}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v9

    check-cast v9, Ljava/lang/Number;

    invoke-virtual {v9}, Ljava/lang/Number;->intValue()I

    move-result v9

    goto :goto_0

    :cond_0
    const/4 v9, 0x0

    :goto_0
    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v10, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v14, v15}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-object/from16 v0, v17

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move/from16 v0, v18

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v20

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move/from16 v0, v21

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move/from16 v0, v22

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-object/from16 v0, v19

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-object/from16 v0, v16

    invoke-virtual {v10, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v10, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method private static final useAll$lambda$0()Lkotlin/Unit;
    .registers 2

    .line 105
    const-string v0, "later"

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method

.method public static final useTransformer([I)[I
    .registers 2

    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 51
    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$8;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    invoke-static {p0, v0}, Lfx/kotlin/lambdas/LambdasKt;->transformAll([ILfx/kotlin/lambdas/Transformer;)[I

    move-result-object p0

    return-object p0
.end method

.method private static final useTransformer$lambda$0(I)I
    .registers 1

    add-int/lit8 p0, p0, 0x1

    return p0
.end method

.method public static final withReceiver()Ljava/lang/String;
    .registers 1

    .line 75
    const-string v0, "r"

    return-object v0
.end method
