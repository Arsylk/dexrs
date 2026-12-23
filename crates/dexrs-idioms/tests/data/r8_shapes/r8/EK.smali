.class public final Lr8/EK;
.super Ljava/lang/Object;

# kotlin.enums.EnumEntriesKt as kotlinc compiles it: enumEntries(E[]) checks its parameter first.

.method public static final enumEntries([Ljava/lang/Enum;)Lr8/EKL;
    .registers 2
    const-string v0, "entries"
    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V
    new-instance v0, Lr8/EKL;
    invoke-direct {v0, p0}, Lr8/EKL;-><init>([Ljava/lang/Enum;)V
    return-object v0
.end method
