.class final synthetic Lfx/kotlin/multifile/Multi__PartBKt;
.super Ljava/lang/Object;
.source "PartB.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0006\n\u0002\u0010\u0008\n\u0002\u0008\u0004\n\u0002\u0010\u000f\n\u0000\n\u0002\u0010 \n\u0002\u0008\u0005\n\u0002\u0018\u0002\n\u0002\u0008\u0004\u001a\u0008\u0010\u0000\u001a\u00020\u0001H\u0000\u001a+\u0010\u000b\u001a\u0004\u0018\u0001H\u000c\"\u000e\u0008\u0000\u0010\u000c*\u0008\u0012\u0004\u0012\u0002H\u000c0\r2\u000c\u0010\u000e\u001a\u0008\u0012\u0004\u0012\u0002H\u000c0\u000f\u00a2\u0006\u0002\u0010\u0010\u001a(\u0010\u0011\u001a\u00020\u00012\u0006\u0010\u0012\u001a\u00020\u00012\u0008\u0008\u0002\u0010\u0013\u001a\u00020\u00012\u0008\u0008\u0002\u0010\u0014\u001a\u00020\u0001H\u0007b\u0002\u0008\u0015\"\u001a\u0010\u0002\u001a\u00020\u0001X\u0086.\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\u0003\u0010\u0004\"\u0004\u0008\u0005\u0010\u0006\"\u0011\u0010\u0007\u001a\u00020\u00088F\u00a2\u0006\u0006\u001a\u0004\u0008\t\u0010\n\"\u001b\u0010\u0016\u001a\u00020\u00018FX\u0086\u0084\u0002\u00a2\u0006\u000c\n\u0004\u0008\u0018\u0010\u0019\u001a\u0004\u0008\u0017\u0010\u0004"
    }
    d2 = {
        "suffix",
        "",
        "lastName",
        "getLastName",
        "()Ljava/lang/String;",
        "setLastName",
        "(Ljava/lang/String;)V",
        "twice",
        "",
        "getTwice",
        "()I",
        "largest",
        "T",
        "",
        "items",
        "",
        "(Ljava/util/List;)Ljava/lang/Comparable;",
        "join",
        "a",
        "b",
        "c",
        "Lkotlin/jvm/JvmOverloads;",
        "lazyValue",
        "getLazyValue",
        "lazyValue$delegate",
        "Lkotlin/Lazy;"
    }
    k = 0x5
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
    xs = "fx/kotlin/multifile/Multi"
.end annotation


# static fields
.field public static lastName:Ljava/lang/String;

.field private static final lazyValue$delegate:Lkotlin/Lazy;


# direct methods
.method public static synthetic $r8$lambda$NBuD71AXlmfOMAwQtiHp3k6l74k()Ljava/lang/String;
    .registers 1

    invoke-static {}, Lfx/kotlin/multifile/Multi__PartBKt;->lazyValue_delegate$lambda$0$Multi__PartBKt()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 1

    .line 27
    new-instance v0, Lfx/kotlin/multifile/Multi__PartBKt$0;

    invoke-direct {v0}, Lfx/kotlin/multifile/Multi__PartBKt$0;-><init>()V

    invoke-static {v0}, Lkotlin/LazyKt;->lazy(Lkotlin/jvm/functions/Function0;)Lkotlin/Lazy;

    move-result-object v0

    sput-object v0, Lfx/kotlin/multifile/Multi__PartBKt;->lazyValue$delegate:Lkotlin/Lazy;

    return-void
.end method

.method public static final getLastName()Ljava/lang/String;
    .registers 1

    .line 10
    sget-object v0, Lfx/kotlin/multifile/Multi__PartBKt;->lastName:Ljava/lang/String;

    if-eqz v0, :cond_0

    return-object v0

    :cond_0
    const-string v0, "lastName"

    invoke-static {v0}, Lkotlin/jvm/internal/Intrinsics;->throwUninitializedPropertyAccessException(Ljava/lang/String;)V

    const/4 v0, 0x0

    return-object v0
.end method

.method public static final getLazyValue()Ljava/lang/String;
    .registers 1

    .line 27
    sget-object v0, Lfx/kotlin/multifile/Multi__PartBKt;->lazyValue$delegate:Lkotlin/Lazy;

    invoke-interface {v0}, Lkotlin/Lazy;->getValue()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static final getTwice()I
    .registers 1

    .line 14
    invoke-static {}, Lfx/kotlin/multifile/Multi;->getHits()I

    move-result v0

    mul-int/lit8 v0, v0, 0x2

    return v0
.end method

.method public static final join(Ljava/lang/String;)Ljava/lang/String;
    .registers 3

    const-string v0, "a"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const/4 v0, 0x0

    const/4 v1, 0x6

    invoke-static {p0, v0, v0, v1, v0}, Lfx/kotlin/multifile/Multi;->join$default(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static final join(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 4

    const-string v0, "a"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "b"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const/4 v0, 0x0

    const/4 v1, 0x4

    invoke-static {p0, p1, v0, v1, v0}, Lfx/kotlin/multifile/Multi;->join$default(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static final join(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "a"    # Ljava/lang/String;
    .param p1, "b"    # Ljava/lang/String;
    .param p2, "c"    # Ljava/lang/String;

    const-string v0, "a"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "b"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "c"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 22
    invoke-static {p0}, Lfx/kotlin/multifile/Multi;->setLastName(Ljava/lang/String;)V

    .line 23
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static synthetic join$default(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/Object;)Ljava/lang/String;
    .registers 5

    .line 21
    and-int/lit8 p4, p3, 0x2

    if-eqz p4, :cond_0

    const-string p1, "b"

    :cond_0
    and-int/lit8 p3, p3, 0x4

    if-eqz p3, :cond_1

    const-string p2, "c"

    :cond_1
    invoke-static {p0, p1, p2}, Lfx/kotlin/multifile/Multi;->join(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final largest(Ljava/util/List;)Ljava/lang/Comparable;
    .registers 2
    .param p0, "items"    # Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T::",
            "Ljava/lang/Comparable<",
            "-TT;>;>(",
            "Ljava/util/List<",
            "+TT;>;)TT;"
        }
    .end annotation

    const-string v0, "items"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 17
    move-object v0, p0

    check-cast v0, Ljava/lang/Iterable;

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->maxOrNull(Ljava/lang/Iterable;)Ljava/lang/Comparable;

    move-result-object v0

    return-object v0
.end method

.method private static final lazyValue_delegate$lambda$0$Multi__PartBKt()Ljava/lang/String;
    .registers 1

    .line 27
    const-string v0, "lazya"

    return-object v0
.end method

.method public static final setLastName(Ljava/lang/String;)V
    .registers 2
    .param p0, "<set-?>"    # Ljava/lang/String;

    const-string v0, "<set-?>"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 10
    sput-object p0, Lfx/kotlin/multifile/Multi__PartBKt;->lastName:Ljava/lang/String;

    return-void
.end method

.method public static final suffix()Ljava/lang/String;
    .registers 1

    .line 7
    const-string v0, ">"

    return-object v0
.end method
