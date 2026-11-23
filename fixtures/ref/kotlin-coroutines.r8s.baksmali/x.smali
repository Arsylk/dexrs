.class public final Lx;
.super Ld;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"


# instance fields
.field public d:I

.field public synthetic e:Ljava/lang/Object;

.field public final synthetic f:La0;

.field public g:I


# direct methods
.method public constructor <init>(La0;Ld;)V
    .registers 3

    .line 1
    iput-object p1, p0, Lx;->f:La0;

    .line 2
    .line 3
    invoke-direct {p0, p2}, Ld;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lx;->e:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lx;->g:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lx;->g:I

    .line 9
    .line 10
    iget-object p1, p0, Lx;->f:La0;

    .line 11
    .line 12
    invoke-virtual {p1, p0}, La0;->a(Ld;)Ljava/lang/Object;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    return-object p0
.end method
