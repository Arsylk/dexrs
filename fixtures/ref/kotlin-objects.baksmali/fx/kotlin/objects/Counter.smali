.class public final Lfx/kotlin/objects/Counter;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/objects/Counter$Companion;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0008\u0018\u0000 \u000b2\u00020\u0001:\u0001\u000bB\u0011\u0008\u0002\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0006\u0010\n\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007R\u001e\u0010\u0008\u001a\u00020\u00032\u0006\u0010\u0008\u001a\u00020\u0003@BX\u0086\u000e\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\t\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/objects/Counter;",
        "",
        "start",
        "",
        "<init>",
        "(I)V",
        "getStart",
        "()I",
        "value",
        "getValue",
        "bump",
        "Companion"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final Companion:Lfx/kotlin/objects/Counter$Companion;

.field public static final LABEL:Ljava/lang/String; = "counter"

.field public static final STEP:I = 0x2

.field private static final created:Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field private static total:I


# instance fields
.field private final start:I

.field private value:I


# direct methods
.method static constructor <clinit>()V
    .registers 2

    new-instance v0, Lfx/kotlin/objects/Counter$Companion;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/objects/Counter$Companion;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    sput-object v0, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    .line 56
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    check-cast v0, Ljava/util/List;

    sput-object v0, Lfx/kotlin/objects/Counter;->created:Ljava/util/List;

    return-void
.end method

.method private constructor <init>(I)V
    .registers 3
    .param p1, "start"    # I

    .line 37
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/objects/Counter;->start:I

    .line 38
    iget v0, p0, Lfx/kotlin/objects/Counter;->start:I

    iput v0, p0, Lfx/kotlin/objects/Counter;->value:I

    .line 37
    return-void
.end method

.method public synthetic constructor <init>(ILkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 3

    invoke-direct {p0, p1}, Lfx/kotlin/objects/Counter;-><init>(I)V

    return-void
.end method

.method public static final synthetic access$getCreated$cp()Ljava/util/List;
    .registers 1

    .line 37
    sget-object v0, Lfx/kotlin/objects/Counter;->created:Ljava/util/List;

    return-object v0
.end method

.method public static final synthetic access$getTotal$cp()I
    .registers 1

    .line 37
    sget v0, Lfx/kotlin/objects/Counter;->total:I

    return v0
.end method

.method public static final synthetic access$setTotal$cp(I)V
    .registers 1
    .param p0, "<set-?>"    # I

    .line 37
    sput p0, Lfx/kotlin/objects/Counter;->total:I

    return-void
.end method

.method public static final getDoubled()I
    .registers 1

    sget-object v0, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v0}, Lfx/kotlin/objects/Counter$Companion;->getDoubled()I

    move-result v0

    .line 66
    return v0
.end method

.method public static final of(I)Lfx/kotlin/objects/Counter;
    .registers 2
    .param p0, "start"    # I
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    sget-object v0, Lfx/kotlin/objects/Counter;->Companion:Lfx/kotlin/objects/Counter$Companion;

    invoke-virtual {v0, p0}, Lfx/kotlin/objects/Counter$Companion;->of(I)Lfx/kotlin/objects/Counter;

    move-result-object v0

    .line 62
    return-object v0
.end method


# virtual methods
.method public final bump()I
    .registers 2

    .line 42
    iget v0, p0, Lfx/kotlin/objects/Counter;->value:I

    add-int/lit8 v0, v0, 0x2

    iput v0, p0, Lfx/kotlin/objects/Counter;->value:I

    .line 43
    sget v0, Lfx/kotlin/objects/Counter;->total:I

    add-int/lit8 v0, v0, 0x1

    sput v0, Lfx/kotlin/objects/Counter;->total:I

    .line 44
    iget v0, p0, Lfx/kotlin/objects/Counter;->value:I

    return v0
.end method

.method public final getStart()I
    .registers 2

    .line 37
    iget v0, p0, Lfx/kotlin/objects/Counter;->start:I

    return v0
.end method

.method public final getValue()I
    .registers 2

    .line 38
    iget v0, p0, Lfx/kotlin/objects/Counter;->value:I

    return v0
.end method
