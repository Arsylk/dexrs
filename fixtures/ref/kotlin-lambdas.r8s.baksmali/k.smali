.class public final synthetic Lk;
.super Ljava/lang/Object;
.source "r8-map-id-a4901dc574d512948347b5773fa18b1c14cdd5f8b0cd13c5378fa8529126d8bf"

# interfaces
.implements Le;


# instance fields
.field public final synthetic a:I

.field public final synthetic b:I


# direct methods
.method public synthetic constructor <init>(II)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput p1, p0, Lk;->a:I

    .line 5
    .line 6
    iput p2, p0, Lk;->b:I

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Ljava/lang/Integer;

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    .line 4
    .line 5
    .line 6
    move-result p1

    .line 7
    iget v0, p0, Lk;->a:I

    .line 8
    .line 9
    iget p0, p0, Lk;->b:I

    .line 10
    .line 11
    add-int/2addr v0, p0

    .line 12
    add-int/2addr v0, p1

    .line 13
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
