.class public final Lr8/EW;
.super Ljava/lang/Object;

# EnumEntriesList with the field R8 made public, which only this class reads.

.field public final X:[Ljava/lang/Enum;

.method public constructor <init>([Ljava/lang/Enum;)V
    .registers 3
    const-string v0, "entries"
    invoke-static {p1, v0}, Lr8/NC;->a(Ljava/lang/Object;Ljava/lang/String;)V
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/EW;->X:[Ljava/lang/Enum;
    return-void
.end method

.method public size()I
    .registers 2
    iget-object v0, p0, Lr8/EW;->X:[Ljava/lang/Enum;
    array-length v0, v0
    return v0
.end method
